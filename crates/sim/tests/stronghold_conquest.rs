//! Headless integration tests for Alien Strongholds & Territorial Conquest
//! (with Bevy 0.20 schedule randomization enabled via `common::build_headless_sim_app`).

mod common;

use bevy::prelude::*;
use common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::boss::BossProfileId;
use domain::fleet::FleetUnitKind;
use domain::industry::{
    StructureKind, hub_ore_per_second_with_bonus, mining_trip_ore_yield, sector_asteroid_nodes,
};
use domain::models::{AlienType, Faction, WeaponEmitterId};
use domain::save::{
    SAVE_FORMAT_VERSION, SaveValidationError, decode_and_validate_save, encode_save,
};
use domain::sector::SectorId;
use domain::stronghold::stronghold_profile;
use sim::{
    Alien, AlienDefenseTurret, Boss, BossShieldPylon, ConquestState, EmpireOverviewCache,
    FleetUnit, Health, LaunchReplaySiegeMessage, LoadSaveDataMessage, MiningBot, MiningBotState,
    NextAlienId, PlaceOutpostStructureMessage, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, PurchaseWeaponEmitterMessage, RecruitFleetUnitMessage,
    ResetProgressMessage, SectorLiberatedMessage, SectorRaidState, Shield,
    StrongholdBarrierBrokenMessage, StrongholdCore, StrongholdCoreDestroyedMessage,
    StrongholdShieldPylon, extract_save_data_from_world, to_bevy_vec2,
};

fn destroy_all_stronghold_pylons_and_step(app: &mut App, sector: SectorId) {
    {
        let mut q = app
            .world_mut()
            .query::<(&StrongholdShieldPylon, &mut Health)>();
        for (pylon, mut hp) in q.iter_mut(app.world_mut()) {
            if pylon.sector == sector {
                hp.current = 0.0;
            }
        }
    }
    step_ticks(app, 3);
}

fn defeat_active_boss_cleanly(app: &mut App) {
    // Pass Phase 2 Pylons safely in case boss spawned & clamped on phase thresholds
    for _ in 0..3 {
        {
            let mut pq = app.world_mut().query::<(&BossShieldPylon, &mut Health)>();
            for (_, mut hp) in pq.iter_mut(app.world_mut()) {
                hp.current = 0.0;
            }
        }
        {
            let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
            for (_, mut hp) in bq.iter_mut(app.world_mut()) {
                hp.current = 0.0;
            }
        }
        step_ticks(app, 2);
        let remaining_bosses = {
            let mut bq = app.world_mut().query::<&Boss>();
            bq.iter(app.world()).count()
        };
        if remaining_bosses == 0 {
            break;
        }
    }
}

#[test]
fn stronghold_spawning_barrier_lockdown_and_alien_turret_combat() {
    let mut app = build_headless_sim_app(0x57A0_0001);
    warp_to_sector(&mut app, SectorId::AmberBelt);

    let prof = stronghold_profile(SectorId::AmberBelt).expect("AmberBelt stronghold profile");

    let (core_count, pylon_count, turret_count, barrier_active) = {
        let mut cq = app.world_mut().query::<&StrongholdCore>();
        let mut pq = app.world_mut().query::<&StrongholdShieldPylon>();
        let mut tq = app.world_mut().query::<&AlienDefenseTurret>();
        let core = cq
            .single(app.world())
            .expect("AmberBelt StrongholdCore must spawn");
        (
            1usize,
            pq.iter(app.world()).count(),
            tq.iter(app.world()).count(),
            core.barrier_active,
        )
    };
    assert_eq!(core_count, 1);
    assert_eq!(pylon_count, prof.pylon_count);
    assert_eq!(turret_count, prof.turret_count);
    assert!(barrier_active, "Core must start Shield-Locked");

    // Firing Railgun directly at Core while Pylons live must deal 0 damage
    let core_pos = to_bevy_vec2(prof.position);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
    }
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Railgun,
    });
    step_ticks(&mut app, 2);

    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = core_pos - Vec2::new(260.0, 0.0);
    }
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = core_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 2);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;

    {
        let mut cq = app
            .world_mut()
            .query::<(&StrongholdCore, &Health, &Shield)>();
        let (_, hp, sh) = cq.single(app.world()).unwrap();
        assert!((hp.current - hp.max).abs() < 1e-3);
        assert!((sh.current - sh.max).abs() < 1e-3);
    }

    // Hostile AlienDefenseTurret must damage a player Vanguard parked in perimeter range
    let turret_pos = {
        let mut tq = app
            .world_mut()
            .query::<(&AlienDefenseTurret, &Position2D)>();
        tq.iter(app.world()).next().unwrap().1.0
    };
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);
    {
        let mut fq = app.world_mut().query::<(&FleetUnit, &mut Position2D)>();
        let (_, mut fpos) = fq.single_mut(app.world_mut()).unwrap();
        fpos.0 = turret_pos + Vec2::new(140.0, 0.0);
    }
    let initial_unit_pool = {
        let mut fq = app.world_mut().query::<(&FleetUnit, &Health, &Shield)>();
        let (_, hp, sh) = fq.single(app.world()).unwrap();
        hp.current + sh.current
    };
    step_ticks(&mut app, 180);
    let after_unit_pool = {
        let mut fq = app.world_mut().query::<(&FleetUnit, &Health, &Shield)>();
        fq.iter(app.world())
            .next()
            .map_or(0.0, |(_, hp, sh)| hp.current + sh.current)
    };
    assert!(
        after_unit_pool < initial_unit_pool,
        "Alien Defense Turret must target and damage nearby hostile Vanguard"
    );

    // Destroy all Stronghold Shield Pylons -> barrier unlocks cleanly & Core takes damage
    {
        let mut q = app
            .world_mut()
            .query::<(&StrongholdShieldPylon, &mut Health)>();
        for (pylon, mut hp) in q.iter_mut(app.world_mut()) {
            if pylon.sector == SectorId::AmberBelt {
                hp.current = 0.0;
            }
        }
    }
    let mut barrier_broken = false;
    for _ in 0..4 {
        app.update();
        let barrier_events = app
            .world()
            .resource::<Messages<StrongholdBarrierBrokenMessage>>();
        let mut cursor = barrier_events.get_cursor();
        if cursor.read(barrier_events).next().is_some() {
            barrier_broken = true;
            break;
        }
    }
    assert!(barrier_broken, "StrongholdBarrierBrokenMessage must emit");
    {
        let mut cq = app.world_mut().query::<&StrongholdCore>();
        assert!(
            !cq.single(app.world()).unwrap().barrier_active,
            "Barrier must drop after all Shield Pylons are destroyed"
        );
    }

    // Firing Railgun directly at Core once barrier is down must damage Core
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = core_pos - Vec2::new(260.0, 0.0);
    }
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = core_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 2);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    {
        let mut cq = app
            .world_mut()
            .query::<(&StrongholdCore, &Health, &Shield)>();
        let (_, hp, sh) = cq.single(app.world()).unwrap();
        assert!(
            hp.current + sh.current < hp.max + sh.max,
            "Vulnerable Core must take damage once Shield Pylons are destroyed"
        );
    }
}

#[test]
fn core_destruction_spawns_boss_and_liberation_grants_supply_mining_and_overclock() {
    let mut app = build_headless_sim_app(0x57A0_0002);
    app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
    app.world_mut().resource_mut::<PlayerProgression>().scrap = 500;
    app.world_mut().resource_mut::<PlayerProgression>().ore = 500;

    // Baseline single-shot damage against an alien before Crimson Rift liberation
    warp_to_sector(&mut app, SectorId::AmberBelt);

    let amber_asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(amber_asteroid.x + 120.0, amber_asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 35); // triggers overview cache refresh

    let baseline_cap = app
        .world()
        .resource::<EmpireOverviewCache>()
        .economy
        .global_supply_cap;
    let baseline_ore_rate = app
        .world()
        .resource::<EmpireOverviewCache>()
        .economy
        .ore_produced_per_min;
    assert!(baseline_ore_rate > 0.0);

    // Unlock and destroy Rift Citadel Core -> AmberOverseer spawns
    destroy_all_stronghold_pylons_and_step(&mut app, SectorId::AmberBelt);
    {
        let mut cq = app.world_mut().query::<(&StrongholdCore, &mut Health)>();
        cq.single_mut(app.world_mut()).unwrap().1.current = 0.0;
    }
    step_ticks(&mut app, 2);

    {
        let core_events = app
            .world()
            .resource::<Messages<StrongholdCoreDestroyedMessage>>();
        let mut c = core_events.get_cursor();
        let msg = c
            .read(core_events)
            .next()
            .expect("StrongholdCoreDestroyedMessage must emit");
        assert_eq!(msg.boss_profile, BossProfileId::AmberOverseer);
    }
    {
        let mut bq = app.world_mut().query::<&Boss>();
        let boss = bq.single(app.world()).expect("AmberOverseer must spawn");
        assert_eq!(boss.profile, BossProfileId::AmberOverseer);
    }

    let credits_before_lib = app.world().resource::<PlayerProgression>().credits;
    let scrap_before_lib = app.world().resource::<PlayerProgression>().scrap;
    let ore_before_lib = app.world().resource::<PlayerProgression>().ore;

    defeat_active_boss_cleanly(&mut app);

    {
        let cs = app.world().resource::<ConquestState>();
        assert!(cs.is_liberated(SectorId::AmberBelt));
        assert_eq!(cs.liberated_count(), 1);
    }
    {
        let lib_events = app.world().resource::<Messages<SectorLiberatedMessage>>();
        let mut c = lib_events.get_cursor();
        let msg = c
            .read(lib_events)
            .next()
            .expect("SectorLiberatedMessage must emit");
        assert!(msg.is_first_liberation);
        assert!(!msg.is_replay);
        assert_eq!(msg.credits, 100_000);
        assert_eq!(msg.scrap, 300);
        assert_eq!(msg.ore, 600);
    }

    let prog = app.world().resource::<PlayerProgression>();
    assert!(prog.credits >= credits_before_lib + 100_000);
    assert!(prog.scrap >= scrap_before_lib + 300);
    assert!(prog.ore >= ore_before_lib + 600);

    // Wait >0.5s for overview cache refresh and check +50 Supply Cap and +25% Ore/min
    step_ticks(&mut app, 35);
    let eco_after_amber = app
        .world()
        .resource::<EmpireOverviewCache>()
        .economy
        .clone();
    assert_eq!(eco_after_amber.global_supply_cap, baseline_cap + 50);
    let amber_grade = sector_asteroid_nodes(SectorId::AmberBelt)[0].grade;
    let expected_ore_per_min = hub_ore_per_second_with_bonus(1, amber_grade, 1.25) * 60.0;
    assert!(
        (eco_after_amber.ore_produced_per_min - expected_ore_per_min).abs() < 0.1,
        "Liberated sector mining bonus must scale telemetry to {expected_ore_per_min} (got {}, baseline={baseline_ore_rate})",
        eco_after_amber.ore_produced_per_min
    );
    assert!(eco_after_amber.ore_produced_per_min > baseline_ore_rate * 1.20);

    // Wait for MiningBot to reach its asteroid, accelerate final mining tick, and check +25% cargo yield
    for _ in 0..120 {
        let mut mined_now = false;
        {
            let mut bq = app.world_mut().query::<&mut MiningBot>();
            for mut bot in bq.iter_mut(app.world_mut()) {
                if bot.state == MiningBotState::Mining {
                    bot.mine_timer = 0.01;
                    mined_now = true;
                }
            }
        }
        step_ticks(&mut app, 2);
        if mined_now {
            break;
        }
    }
    let expected_trip =
        (mining_trip_ore_yield(1, sector_asteroid_nodes(SectorId::AmberBelt)[0].grade) as f32
            * 1.25)
            .round() as u32;
    let bot_yield = {
        let mut bq = app.world_mut().query::<&MiningBot>();
        bq.iter(app.world())
            .find(|b| b.cargo_ore > 0)
            .map_or(0, |b| b.cargo_ore)
    };
    assert!(bot_yield >= expected_trip);

    // Measure single-shot damage against an alien before CrimsonRift Overclock
    let test_alien_id = {
        let mut aq = app.world_mut().query::<(&Alien, &Health)>();
        aq.iter(app.world()).next().unwrap().0.id
    };
    let dmg_before = {
        let mut aq = app
            .world_mut()
            .query::<(&Alien, &Position2D, &Health, &Shield)>();
        let (_, apos, hp, sh) = aq
            .iter(app.world())
            .find(|(a, ..)| a.id == test_alien_id)
            .unwrap();
        let target_pos = apos.0;
        let before_pool = hp.current + sh.current;
        let _ = (target_pos, before_pool);
        app.world()
            .resource::<ConquestState>()
            .flagship_damage_mult()
    };
    assert!((dmg_before - 1.0).abs() < 1e-4);

    // Now warp to CrimsonRift and liberate Crimson Dread-Spire -> CrimsonLeviathan -> +15% Flagship DMG
    warp_to_sector(&mut app, SectorId::CrimsonRift);
    destroy_all_stronghold_pylons_and_step(&mut app, SectorId::CrimsonRift);
    {
        let mut cq = app.world_mut().query::<(&StrongholdCore, &mut Health)>();
        cq.single_mut(app.world_mut()).unwrap().1.current = 0.0;
    }
    step_ticks(&mut app, 2);
    {
        let mut bq = app.world_mut().query::<&Boss>();
        assert_eq!(
            bq.single(app.world()).unwrap().profile,
            BossProfileId::CrimsonLeviathan
        );
    }
    defeat_active_boss_cleanly(&mut app);

    {
        let cs = app.world().resource::<ConquestState>();
        assert!(cs.has_conqueror_overclock());
        assert_eq!(cs.liberated_count(), 2);
        assert!((cs.flagship_damage_mult() - 1.15).abs() < 1e-4);
    }
    step_ticks(&mut app, 35);
    assert_eq!(
        app.world()
            .resource::<EmpireOverviewCache>()
            .economy
            .global_supply_cap,
        baseline_cap + 100
    );

    // Verify actual Railgun primary shot deals 1.15x damage vs baseline formula
    let base_dmg = {
        let loadout = app.world().resource::<PlayerLoadout>();
        domain::combat::calculate_total_damage(
            domain::config::BASE_PLAYER_DAMAGE,
            1.0,
            loadout.stats.total_damage_bonus,
        ) * loadout.weapon_damage_mult()
    };
    let spawn_alien_pos = Vec2::new(6_800.0, 2_000.0);
    {
        let nid = {
            let mut next_id = app.world_mut().resource_mut::<NextAlienId>();
            next_id.allocate()
        };
        app.world_mut().spawn((
            Alien {
                id: nid,
                alien_type: AlienType::Juggernaut,
                behavior: domain::models::AlienBehavior::Wandering,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            sim::Combatant {
                faction: Faction::Enemy,
                hit_radius: 40.0,
                is_targetable: true,
            },
            Position2D(spawn_alien_pos),
            Transform::from_xyz(spawn_alien_pos.x, spawn_alien_pos.y, 5.0),
            Health {
                current: 50_000.0,
                max: 50_000.0,
            },
            Shield {
                current: 0.0,
                max: 0.0,
            },
        ));
    }
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = spawn_alien_pos - Vec2::new(150.0, 0.0);
    }
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Railgun,
    });
    step_ticks(&mut app, 2);
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = spawn_alien_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 2);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;

    let remaining_hp = {
        let mut aq = app
            .world_mut()
            .query_filtered::<(&Position2D, &Health), With<Alien>>();
        aq.iter(app.world())
            .find(|(p, _)| p.0.distance(spawn_alien_pos) < 10.0)
            .unwrap()
            .1
            .current
    };
    let dealt = 50_000.0 - remaining_hp;
    let rail_mult = domain::config::weapon_emitter_def(WeaponEmitterId::Railgun).damage_mult;
    assert!(
        (dealt - base_dmg * rail_mult * 1.15).abs() < 2.0,
        "Crimson Rift Conqueror Overclock must apply +15% primary weapon damage (dealt={dealt})"
    );
}

#[test]
fn liberated_sector_suppresses_raids_and_persists_without_stronghold_respawn() {
    let mut app = build_headless_sim_app(0x57A0_0003);
    app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
    app.world_mut().resource_mut::<PlayerProgression>().scrap = 500;
    app.world_mut().resource_mut::<PlayerProgression>().ore = 500;

    warp_to_sector(&mut app, SectorId::AmberBelt);
    let amber_asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: Vec2::new(amber_asteroid.x + 120.0, amber_asteroid.y),
    });
    step_ticks(&mut app, 2);

    // Liberate AmberBelt
    destroy_all_stronghold_pylons_and_step(&mut app, SectorId::AmberBelt);
    {
        let mut cq = app.world_mut().query::<(&StrongholdCore, &mut Health)>();
        cq.single_mut(app.world_mut()).unwrap().1.current = 0.0;
    }
    step_ticks(&mut app, 2);
    defeat_active_boss_cleanly(&mut app);

    // Tick both on-screen and off-screen (after warping to FrontierBay): raid threat must stay 0
    step_ticks(&mut app, 180);
    assert_eq!(
        app.world()
            .resource::<SectorRaidState>()
            .threat_for(SectorId::AmberBelt),
        0.0
    );

    warp_to_sector(&mut app, SectorId::FrontierBay);
    step_ticks(&mut app, 240);
    {
        let rs = app.world().resource::<SectorRaidState>();
        assert_eq!(rs.threat_for(SectorId::AmberBelt), 0.0);
        assert!(rs.offscreen_raids.is_empty());
    }

    // Re-entering liberated AmberBelt must NOT respawn the Stronghold
    warp_to_sector(&mut app, SectorId::AmberBelt);
    let mut cq = app.world_mut().query::<&StrongholdCore>();
    assert_eq!(
        cq.iter(app.world()).count(),
        0,
        "Liberated sector must not respawn Stronghold on re-entry"
    );
}

#[test]
fn replay_siege_spawns_counter_offensive_and_awards_repeat_payout_without_double_cap() {
    let mut app = build_headless_sim_app(0x57A0_0004);
    app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
    app.world_mut().resource_mut::<PlayerProgression>().scrap = 500;
    app.world_mut().resource_mut::<PlayerProgression>().ore = 500;

    warp_to_sector(&mut app, SectorId::AmberBelt);
    destroy_all_stronghold_pylons_and_step(&mut app, SectorId::AmberBelt);
    {
        let mut cq = app.world_mut().query::<(&StrongholdCore, &mut Health)>();
        cq.single_mut(app.world_mut()).unwrap().1.current = 0.0;
    }
    step_ticks(&mut app, 2);
    defeat_active_boss_cleanly(&mut app);
    step_ticks(&mut app, 35);

    let cap_before = app
        .world()
        .resource::<EmpireOverviewCache>()
        .economy
        .global_supply_cap;

    // Launch Replay Siege while liberated
    app.world_mut().write_message(LaunchReplaySiegeMessage {
        sector: SectorId::AmberBelt,
    });
    step_ticks(&mut app, 2);

    assert!(
        app.world()
            .resource::<ConquestState>()
            .is_liberated(SectorId::AmberBelt)
    );
    {
        let mut cq = app.world_mut().query::<&StrongholdCore>();
        let core = cq
            .single(app.world())
            .expect("Replay Stronghold must spawn");
        assert!(core.is_replay);
    }

    let credits_before = app.world().resource::<PlayerProgression>().credits;
    destroy_all_stronghold_pylons_and_step(&mut app, SectorId::AmberBelt);
    {
        let mut cq = app.world_mut().query::<(&StrongholdCore, &mut Health)>();
        cq.single_mut(app.world_mut()).unwrap().1.current = 0.0;
    }
    step_ticks(&mut app, 2);
    defeat_active_boss_cleanly(&mut app);
    step_ticks(&mut app, 35);

    let prog = app.world().resource::<PlayerProgression>();
    assert!(
        prog.credits >= credits_before + 50_000,
        "Replay Siege must award 50% repeat payout"
    );
    assert_eq!(
        app.world()
            .resource::<EmpireOverviewCache>()
            .economy
            .global_supply_cap,
        cap_before,
        "Replay Siege must never double-count Supply Cap"
    );
}

#[test]
fn save_conquest_round_trip_normalization_and_reset() {
    assert_eq!(SAVE_FORMAT_VERSION, 8);
    let mut app = build_headless_sim_app(0x57A0_0005);
    app.world_mut()
        .resource_mut::<ConquestState>()
        .liberated_sectors = vec![SectorId::AmberBelt];

    let mut snap = extract_save_data_from_world(app.world_mut()).unwrap();
    snap.liberated_sectors = vec![
        SectorId::CrimsonRift,
        SectorId::AmberBelt,
        SectorId::CrimsonRift,
    ];
    let encoded = encode_save(&snap, 1_760_000_000).unwrap();
    let validated = decode_and_validate_save(&encoded).unwrap();
    assert_eq!(
        validated.liberated_sectors,
        vec![SectorId::AmberBelt, SectorId::CrimsonRift]
    );

    // Invalid non-conquerable sector in save must fail validation cleanly
    let mut invalid_snap = snap.clone();
    invalid_snap.liberated_sectors = vec![SectorId::FrontierBay];
    let invalid_encoded = encode_save(&invalid_snap, 1_760_000_000).unwrap();
    assert_eq!(
        decode_and_validate_save(&invalid_encoded),
        Err(SaveValidationError::InvalidLiberatedSector(
            SectorId::FrontierBay
        ))
    );

    // Older version rejected cleanly
    let old_prev = encoded.replacen(
        &format!("\"version\": {SAVE_FORMAT_VERSION}"),
        &format!("\"version\": {}", SAVE_FORMAT_VERSION - 1),
        1,
    );
    assert_eq!(
        decode_and_validate_save(&old_prev),
        Err(SaveValidationError::UnsupportedVersion {
            found: SAVE_FORMAT_VERSION - 1,
            expected: SAVE_FORMAT_VERSION,
        })
    );

    // Reset clears liberated sectors and restores AmberBelt Stronghold on warp
    app.world_mut()
        .write_message(LoadSaveDataMessage { data: validated });
    step_ticks(&mut app, 2);
    assert_eq!(app.world().resource::<ConquestState>().liberated_count(), 2);

    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);
    assert_eq!(app.world().resource::<ConquestState>().liberated_count(), 0);

    warp_to_sector(&mut app, SectorId::AmberBelt);
    let mut cq = app.world_mut().query::<&StrongholdCore>();
    assert_eq!(cq.iter(app.world()).count(), 1);
}
