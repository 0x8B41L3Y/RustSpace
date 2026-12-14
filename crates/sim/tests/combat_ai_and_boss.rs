//! Headless integration tests for Combat & AI Overhaul + Reusable 3-Phase Boss Engine.
//!
//! Uses `common::{build_headless_sim_app, step_ticks, warp_to_sector}` with Bevy 0.20
//! schedule ambiguity detection and randomized `FixedUpdate` execution order.

mod common;

use bevy::prelude::*;
use domain::boss::{
    BOSS_PHASE2_HP_THRESHOLD, BOSS_PYLON_COUNT, BossPhase, BossProfileId, boss_profile,
};
use domain::config::{BASE_SAFE_ZONE, alien_hit_radius, alien_stats};
use domain::fleet::{FleetAssignment, FleetUnitKind};
use domain::loot::LootKind;
use domain::math::shortest_angle_diff;
use domain::models::{AlienBehavior, AlienType, Faction, WeaponEmitterId};
use domain::sector::{SectorId, sector_definition};
use sim::{
    Alien, AlienWander, Boss, BossDefeatedMessage, BossLockdownBrokenMessage,
    BossPhaseChangedMessage, BossPylonDestroyedMessage, BossShieldPylon, BossSweepingBeam,
    CombatDamageTimer, Combatant, DashState, DevCommandMessage, FireCooldown, FleetOrder,
    FleetUnit, Health, JuggernautBarrage, LaserProjectile, LootPickup, Player, PlayerInput,
    PlayerLoadout, PlayerProgression, Position2D, ResetProgressMessage, SectorScoped, Shield,
    ShieldTether, SniperTelegraph, SquadMember, StatusEffects, SwarmerLunge,
};

use common::{build_headless_sim_app, step_ticks, warp_to_sector};

fn clear_all_sector_aliens_and_loot(app: &mut App) {
    let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
    let entities: Vec<Entity> = q.iter(app.world()).collect();
    for e in entities {
        app.world_mut().despawn(e);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_custom_alien(
    app: &mut App,
    id: u64,
    alien_type: AlienType,
    pos: Vec2,
    hp: f32,
    shield: f32,
    fire_cd: f32,
    squad_id: Option<u64>,
) -> Entity {
    let mut cmd = app.world_mut().spawn((
        SectorScoped,
        Alien {
            id,
            alien_type,
            behavior: AlienBehavior::Wandering,
            orbit_direction: 1.0,
            heading: 0.0,
        },
        Combatant {
            faction: Faction::Enemy,
            hit_radius: alien_hit_radius(alien_type),
            is_targetable: true,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 5.0),
        Health {
            current: hp,
            max: hp,
        },
        Shield {
            current: shield,
            max: shield,
        },
        CombatDamageTimer::default(),
        FireCooldown(fire_cd),
        StatusEffects::default(),
        AlienWander {
            heading: 0.0,
            retarget_timer: 5.0,
        },
    ));
    if alien_type == AlienType::Juggernaut {
        cmd.insert(JuggernautBarrage::default());
    }
    if let Some(sq) = squad_id {
        cmd.insert(SquadMember { squad_id: sq });
    }
    cmd.id()
}

fn spawn_test_fleet_unit(app: &mut App, id: u64, kind: FleetUnitKind, pos: Vec2) -> Entity {
    app.world_mut()
        .spawn((
            FleetUnit {
                id,
                kind,
                heading: 0.0,
                order: FleetOrder::HoldPosition(pos),
                slot_index: 0,
                assignment: FleetAssignment::FlagshipWing,
                sweep_patrol_index: 0,
            },
            Combatant {
                faction: Faction::Player,
                hit_radius: 16.0,
                is_targetable: true,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 6.0),
            Health {
                current: 5_000.0,
                max: 5_000.0,
            },
            Shield {
                current: 5_000.0,
                max: 5_000.0,
            },
            CombatDamageTimer::default(),
            FireCooldown(0.0),
        ))
        .id()
}

#[test]
fn test_archetype_attacks_sniper_lock_on_and_weaver_single_step() {
    let mut app = build_headless_sim_app(0xA100_0001);
    clear_all_sector_aliens_and_loot(&mut app);

    // Move player into open space away from Base Safe Zone
    let player_pos = Vec2::new(2_500.0, 2_200.0);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut Health, &mut Shield), With<Player>>();
        let (mut p_pos, mut p_hp, mut p_sh) = pq.single_mut(app.world_mut()).unwrap();
        p_pos.0 = player_pos;
        p_hp.max = 200_000.0;
        p_hp.current = 200_000.0;
        p_sh.max = 100_000.0;
        p_sh.current = 100_000.0;
    }

    // 1. Skirmisher fires a 3-shot angled fan volley
    let skirmisher = spawn_custom_alien(
        &mut app,
        1001,
        AlienType::Skirmisher,
        player_pos + Vec2::new(300.0, 0.0),
        5_000.0,
        5_000.0,
        0.02,
        None,
    );
    step_ticks(&mut app, 4);
    let sk_bolts: Vec<f32> = {
        let mut q = app.world_mut().query::<&LaserProjectile>();
        q.iter(app.world())
            .filter(|p| p.owner_entity == Some(skirmisher))
            .map(|p| p.angle)
            .collect()
    };
    assert_eq!(sk_bolts.len(), 3, "Skirmisher must fire 3-shot fan volley");
    assert!(
        shortest_angle_diff(sk_bolts[0], sk_bolts[1]).abs() > 0.05
            && shortest_angle_diff(sk_bolts[1], sk_bolts[2]).abs() > 0.05,
        "Skirmisher 3-shot bolts must be angled apart: {sk_bolts:?}"
    );
    app.world_mut().despawn(skirmisher);

    // 2. Sniper tracks during first 0.50s, locks angle for final 0.25s, and fires along locked_angle
    let sniper_pos = player_pos + Vec2::new(420.0, 0.0);
    let sniper = spawn_custom_alien(
        &mut app,
        1002,
        AlienType::Sniper,
        sniper_pos,
        4_000.0,
        4_000.0,
        0.02,
        None,
    );
    // Start telegraph (~0.05s)
    step_ticks(&mut app, 4);
    let initial_tele = *app
        .world()
        .get::<SniperTelegraph>(sniper)
        .expect("Sniper should enter SniperTelegraph");
    assert!(
        !initial_tele.locked,
        "Sniper must track before final 0.25s window"
    );

    // Advance 0.55s (33 ticks) into the locked final 0.25s window
    step_ticks(&mut app, 33);
    let locked_tele = *app
        .world()
        .get::<SniperTelegraph>(sniper)
        .expect("Sniper should still be in final locked telegraph");
    assert!(
        locked_tele.locked,
        "Sniper must lock angle in final 0.25s window"
    );
    let locked_angle = locked_tele.locked_angle;

    // Move player sharply perpendicular to dodge
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = player_pos + Vec2::new(0.0, 260.0);
    }

    // Finish telegraph (~0.25s -> 16 ticks)
    step_ticks(&mut app, 18);
    assert!(
        app.world().get::<SniperTelegraph>(sniper).is_none(),
        "SniperTelegraph must clear after firing"
    );
    let sniper_bolt = {
        let mut q = app.world_mut().query::<&LaserProjectile>();
        q.iter(app.world())
            .find(|p| p.owner_entity == Some(sniper))
            .copied()
            .expect("Sniper must fire shot at completion")
    };
    assert!(
        shortest_angle_diff(sniper_bolt.angle, locked_angle).abs() < 1e-4,
        "Sniper shot must follow locked_angle ({locked_angle}), got {}",
        sniper_bolt.angle
    );
    app.world_mut().despawn(sniper);

    // 3. Swarmer triggers 0.40s lunge telegraph within 280px, lunges, and fires 2-shot snap burst
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = player_pos;
    }
    let swarmer = spawn_custom_alien(
        &mut app,
        1003,
        AlienType::Swarmer,
        player_pos + Vec2::new(220.0, 0.0),
        3_000.0,
        3_000.0,
        0.02,
        None,
    );
    step_ticks(&mut app, 3);
    assert!(
        app.world().get::<SwarmerLunge>(swarmer).is_some(),
        "Swarmer within 280px must enter SwarmerLunge telegraph"
    );
    // Advance up to 48 ticks, capturing the 2-shot snap burst on the tick it fires
    let mut swarmer_bolts = 0usize;
    for _ in 0..48 {
        step_ticks(&mut app, 1);
        let count = {
            let mut q = app.world_mut().query::<&LaserProjectile>();
            q.iter(app.world())
                .filter(|p| p.owner_entity == Some(swarmer))
                .count()
        };
        if count > 0 {
            swarmer_bolts = count;
            break;
        }
    }
    assert_eq!(
        swarmer_bolts, 2,
        "Swarmer lunge must fire 2-shot snap burst"
    );
    app.world_mut().despawn(swarmer);

    // 4. Juggernaut fires 5-bolt spread salvo on 3rd attack after 0.65s telegraph
    let jugg = spawn_custom_alien(
        &mut app,
        1004,
        AlienType::Juggernaut,
        player_pos + Vec2::new(340.0, 0.0),
        25_000.0,
        20_000.0,
        0.02,
        None,
    );
    // Simulate 2 prior attacks so the very next attack triggers the 3rd-attack barrage
    app.world_mut()
        .get_mut::<JuggernautBarrage>(jugg)
        .unwrap()
        .attack_count = 2;
    step_ticks(&mut app, 3);
    assert!(
        app.world()
            .get::<JuggernautBarrage>(jugg)
            .unwrap()
            .telegraph_timer
            > 0.0,
        "Juggernaut 3rd attack must start 0.65s barrage telegraph"
    );
    // Wait ~0.70s (42 ticks) for barrage release
    step_ticks(&mut app, 42);
    let jugg_bolts = {
        let mut q = app.world_mut().query::<&LaserProjectile>();
        q.iter(app.world())
            .filter(|p| p.owner_entity == Some(jugg))
            .count()
    };
    assert_eq!(
        jugg_bolts, 5,
        "Juggernaut telegraphed barrage must fire 5-bolt spread salvo"
    );
    app.world_mut().despawn(jugg);

    // 5. Tethered AegisWeaver moves at true single-step speed (no double-move bug)
    let injured_ally = spawn_custom_alien(
        &mut app,
        1005,
        AlienType::Juggernaut,
        player_pos + Vec2::new(2_400.0, 0.0),
        25_000.0,
        20_000.0,
        99.0,
        None,
    );
    app.world_mut()
        .get_mut::<Shield>(injured_ally)
        .unwrap()
        .current = 5_000.0;
    let weaver_start = player_pos + Vec2::new(2_620.0, 0.0);
    let weaver = spawn_custom_alien(
        &mut app,
        1006,
        AlienType::AegisWeaver,
        weaver_start,
        4_500.0,
        9_000.0,
        99.0,
        None,
    );
    // Prime tether on tick 1
    step_ticks(&mut app, 2);
    assert!(
        app.world().get::<ShieldTether>(weaver).is_some(),
        "AegisWeaver should tether to injured ally"
    );

    let max_step = alien_stats(AlienType::AegisWeaver).chase_speed;
    for _ in 0..10 {
        let before = app.world().get::<Position2D>(weaver).unwrap().0;
        step_ticks(&mut app, 1);
        let after = app.world().get::<Position2D>(weaver).unwrap().0;
        let moved = before.distance(after);
        assert!(
            moved <= max_step + 0.15,
            "AegisWeaver moved {moved}px in 1 tick (max single-step {max_step}px) — double-movement bug!"
        );
    }
    let _ = injured_ally;
}

#[test]
fn test_coordinated_squads_and_shared_aggro() {
    let mut app = build_headless_sim_app(0xA100_0002);

    // Warp to AmberBelt & CrimsonRift and validate squad linking & caps
    warp_to_sector(&mut app, SectorId::AmberBelt);
    {
        let def = sector_definition(SectorId::AmberBelt);
        let mut q = app.world_mut().query::<(&Alien, Option<&SquadMember>)>();
        let mut total = 0usize;
        let mut squad_linked = 0usize;
        let mut juggs = 0usize;
        let mut carriers = 0usize;
        for (a, sq) in q.iter(app.world()) {
            total += 1;
            if sq.is_some() {
                squad_linked += 1;
            }
            if a.alien_type == AlienType::Juggernaut {
                juggs += 1;
            }
            if a.alien_type == AlienType::HiveCarrier {
                carriers += 1;
            }
        }
        assert_eq!(total, def.alien_cap, "AmberBelt must spawn exact alien_cap");
        assert_eq!(
            squad_linked, total,
            "All AmberBelt spawns must belong to squads"
        );
        assert!(juggs <= def.max_juggernauts);
        assert!(carriers <= def.max_carriers);
    }

    warp_to_sector(&mut app, SectorId::CrimsonRift);
    {
        let def = sector_definition(SectorId::CrimsonRift);
        let mut q = app.world_mut().query::<(&Alien, Option<&SquadMember>)>();
        let mut total = 0usize;
        let mut squad_linked = 0usize;
        let mut juggs = 0usize;
        let mut carriers = 0usize;
        for (a, sq) in q.iter(app.world()) {
            total += 1;
            if sq.is_some() {
                squad_linked += 1;
            }
            if a.alien_type == AlienType::Juggernaut {
                juggs += 1;
            }
            if a.alien_type == AlienType::HiveCarrier {
                carriers += 1;
            }
        }
        assert_eq!(
            total, def.alien_cap,
            "CrimsonRift must spawn exact alien_cap"
        );
        assert_eq!(
            squad_linked, total,
            "All CrimsonRift spawns must belong to squads"
        );
        assert!(juggs <= def.max_juggernauts);
        assert!(carriers <= def.max_carriers);
    }

    // Shared squad aggro test (member A detects player at 500px; squadmate B is 850px away from A
    // and > 1100px from player so B cannot see player solo, yet alerts via 900px squad link)
    clear_all_sector_aliens_and_loot(&mut app);
    let player_pos = Vec2::new(2_000.0, 2_000.0);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = player_pos;
    }

    let member_a = spawn_custom_alien(
        &mut app,
        2001,
        AlienType::Swarmer,
        player_pos + Vec2::new(500.0, 0.0),
        3_000.0,
        3_000.0,
        99.0,
        Some(42),
    );
    let member_b = spawn_custom_alien(
        &mut app,
        2002,
        AlienType::Skirmisher,
        player_pos + Vec2::new(1_250.0, 0.0), // 750px from A (<900px), 1250px from player (>800px)
        5_000.0,
        5_000.0,
        99.0,
        Some(42),
    );

    step_ticks(&mut app, 2);
    assert_eq!(
        app.world().get::<Alien>(member_a).unwrap().behavior,
        AlienBehavior::Chasing
    );
    assert_eq!(
        app.world().get::<Alien>(member_b).unwrap().behavior,
        AlienBehavior::Chasing,
        "Squadmate B within 900px of alerted squadmate A must engage together"
    );
}

#[test]
fn test_three_phase_boss_lifecycle_pylon_lockdown_and_fleet_priority() {
    let mut app = build_headless_sim_app(0xA100_0003);
    clear_all_sector_aliens_and_loot(&mut app);

    // Give player high HP/Shield and Railgun outside Safe Zone
    let player_pos = Vec2::new(3_000.0, 2_000.0);
    {
        let mut loadout = app.world_mut().resource_mut::<PlayerLoadout>();
        loadout
            .unlocked_weapon_emitters
            .push(WeaponEmitterId::Railgun);
        loadout.active_weapon_emitter = WeaponEmitterId::Railgun;
    }
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut Health, &mut Shield), With<Player>>();
        let (mut p_pos, mut p_hp, mut p_sh) = pq.single_mut(app.world_mut()).unwrap();
        p_pos.0 = player_pos;
        p_hp.max = 200_000.0;
        p_hp.current = 200_000.0;
        p_sh.max = 100_000.0;
        p_sh.current = 100_000.0;
    }

    // Spawn AmberOverseer via DevCommandMessage::SpawnBoss
    app.world_mut()
        .write_message(DevCommandMessage::SpawnBoss(Some(
            BossProfileId::AmberOverseer,
        )));
    step_ticks(&mut app, 2);

    let boss_entity = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Boss>>();
        q.single(app.world())
            .expect("DevCommand SpawnBoss must spawn Boss")
    };
    let boss_comp = *app.world().get::<Boss>(boss_entity).unwrap();
    assert_eq!(boss_comp.phase, BossPhase::Phase1Pressure);
    let prof = boss_profile(BossProfileId::AmberOverseer);

    // 1. Phase 1 Sweeping Beam: verify Dash invulnerability and Base Safe Zone protection + live hit
    let boss_pos = app.world().get::<Position2D>(boss_entity).unwrap().0;
    let target_pos = boss_pos + Vec2::new(300.0, 0.0);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut DashState), With<Player>>();
        let (mut p_pos, mut dash) = pq.single_mut(app.world_mut()).unwrap();
        p_pos.0 = target_pos;
        dash.active_timer = 0.5; // Dashing invulnerability!
        dash.start = target_pos;
        dash.end = target_pos;
    }
    app.world_mut()
        .entity_mut(boss_entity)
        .insert(BossSweepingBeam {
            start_angle: 0.0,
            sweep_direction: 1.0,
            telegraph_timer: 0.0,
            sweep_elapsed: 0.0,
            tick_accumulator: 0.25,
        });
    let sh_before_dash = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<Player>>();
        q.single(app.world()).unwrap().current
    };
    step_ticks(&mut app, 1);
    let sh_after_dash = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<Player>>();
        q.single(app.world()).unwrap().current
    };
    assert_eq!(
        sh_before_dash, sh_after_dash,
        "Sweeping beam must NOT damage player during Dash invulnerability"
    );

    // Now disable dash and re-trigger beam sweep directly over player -> must deal damage
    let b_pos = app.world().get::<Position2D>(boss_entity).unwrap().0;
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut DashState), With<Player>>();
        let (mut p_pos, mut dash) = pq.single_mut(app.world_mut()).unwrap();
        p_pos.0 = b_pos + Vec2::new(300.0, 0.0);
        dash.active_timer = 0.0;
    }
    app.world_mut()
        .entity_mut(boss_entity)
        .insert(BossSweepingBeam {
            start_angle: 0.0,
            sweep_direction: 1.0,
            telegraph_timer: 0.0,
            sweep_elapsed: 0.0,
            tick_accumulator: 0.25,
        });
    step_ticks(&mut app, 1);
    let sh_after_beam = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<Player>>();
        q.single(app.world()).unwrap().current
    };
    assert!(
        sh_after_beam < sh_after_dash,
        "Exposed player inside sweeping beam must take damage"
    );
    app.world_mut()
        .entity_mut(boss_entity)
        .remove::<BossSweepingBeam>();

    // Safe Zone check: move player into Base Safe Zone, place beam pointing at safe zone center
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 =
            Vec2::new(BASE_SAFE_ZONE.center().x, BASE_SAFE_ZONE.center().y);
    }
    {
        let mut b_pos = app.world_mut().get_mut::<Position2D>(boss_entity).unwrap();
        b_pos.0 = Vec2::new(BASE_SAFE_ZONE.center().x - 320.0, BASE_SAFE_ZONE.center().y);
    }
    app.world_mut()
        .entity_mut(boss_entity)
        .insert(BossSweepingBeam {
            start_angle: 0.0,
            sweep_direction: 1.0,
            telegraph_timer: 0.0,
            sweep_elapsed: 0.0,
            tick_accumulator: 0.25,
        });
    let sh_in_base_before = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<Player>>();
        q.single(app.world()).unwrap().current
    };
    step_ticks(&mut app, 1);
    let sh_in_base_after = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<Player>>();
        q.single(app.world()).unwrap().current
    };
    assert_eq!(
        sh_in_base_before, sh_in_base_after,
        "Sweeping beam must never damage player inside Base Safe Zone"
    );
    app.world_mut()
        .entity_mut(boss_entity)
        .remove::<BossSweepingBeam>();

    // 2. Burst-damage clamp: move boss & player out, set Boss HP to 75%, deal massive 1-tick hit
    // (dropping toward 30%) via Railgun -> must clamp at 70% and enter Phase2ShieldLockdown
    let arena_pos = Vec2::new(3_200.0, 2_000.0);
    {
        let mut b_pos = app.world_mut().get_mut::<Position2D>(boss_entity).unwrap();
        b_pos.0 = arena_pos;
        let mut b_hp = app.world_mut().get_mut::<Health>(boss_entity).unwrap();
        b_hp.current = b_hp.max * 0.75;
        let mut b_sh = app.world_mut().get_mut::<Shield>(boss_entity).unwrap();
        b_sh.current = 0.0;
    }
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut FireCooldown), With<Player>>();
        let (mut p_pos, mut cd) = pq.single_mut(app.world_mut()).unwrap();
        p_pos.0 = arena_pos - Vec2::new(220.0, 0.0);
        cd.0 = 0.0;
    }
    // Give huge damage bonus so one Railgun beam exceeds 45% max HP
    {
        let mut loadout = app.world_mut().resource_mut::<PlayerLoadout>();
        loadout.stats.total_damage_bonus = 40_000.0;
    }
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = arena_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 2);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;

    let boss_after_burst = *app.world().get::<Boss>(boss_entity).unwrap();
    let hp_after_burst = app.world().get::<Health>(boss_entity).unwrap().current;
    assert_eq!(
        boss_after_burst.phase,
        BossPhase::Phase2ShieldLockdown,
        "Massive burst damage must enter Phase 2 Shield Lockdown instead of skipping it"
    );
    assert!(
        (hp_after_burst - prof.max_hp * BOSS_PHASE2_HP_THRESHOLD).abs() < 1.0,
        "Boss HP must clamp at 70% ({}), got {hp_after_burst}",
        prof.max_hp * BOSS_PHASE2_HP_THRESHOLD
    );
    assert!(boss_after_burst.is_invulnerable());

    let pylons: Vec<Entity> = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<BossShieldPylon>>();
        q.iter(app.world()).collect()
    };
    assert_eq!(
        pylons.len(),
        BOSS_PYLON_COUNT,
        "Phase 2 must spawn 3 Shield Pylons"
    );

    // Verify BossPhaseChangedMessage was emitted
    {
        let msgs = app.world().resource::<Messages<BossPhaseChangedMessage>>();
        let mut cursor = msgs.get_cursor();
        assert!(
            cursor
                .read(msgs)
                .any(|m| m.phase == BossPhase::Phase2ShieldLockdown),
            "BossPhaseChangedMessage for Phase 2 must be emitted"
        );
    }

    // 3. Invulnerability check + AegisWeaver must NOT heal or tether to invulnerable Boss
    let boss_cur_pos = app.world().get::<Position2D>(boss_entity).unwrap().0;
    let weaver = spawn_custom_alien(
        &mut app,
        3001,
        AlienType::AegisWeaver,
        boss_cur_pos + Vec2::new(80.0, 0.0),
        4_500.0,
        9_000.0,
        99.0,
        None,
    );
    {
        let mut b_sh = app.world_mut().get_mut::<Shield>(boss_entity).unwrap();
        b_sh.current = 10_000.0;
    }
    // Switch to Pulse inside the 175px pylon orbit ring so the shot hits ONLY the Boss directly
    {
        let mut loadout = app.world_mut().resource_mut::<PlayerLoadout>();
        loadout.stats.total_damage_bonus = 0.0;
        loadout.active_weapon_emitter = WeaponEmitterId::Pulse;
    }
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut FireCooldown), With<Player>>();
        let (mut p_pos, mut cd) = pq.single_mut(app.world_mut()).unwrap();
        p_pos.0 = boss_cur_pos - Vec2::new(100.0, 0.0);
        cd.0 = 0.0;
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = boss_cur_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 8);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;

    assert!(
        (app.world().get::<Health>(boss_entity).unwrap().current - hp_after_burst).abs() < 1e-3,
        "Invulnerable Boss must take zero direct damage while Pylons live"
    );
    if let Some(tether) = app.world().get::<ShieldTether>(weaver) {
        assert_ne!(
            tether.target_entity, boss_entity,
            "AegisWeaver must NOT tether to an invulnerable Boss"
        );
    }
    app.world_mut().despawn(weaver);

    // 4. Allied FleetUnit prioritizes live Shield Pylons over invulnerable Boss
    let pylon_0_pos = app.world().get::<Position2D>(pylons[0]).unwrap().0;
    let frigate = spawn_test_fleet_unit(
        &mut app,
        4001,
        FleetUnitKind::SiegeFrigate,
        pylon_0_pos + Vec2::new(140.0, 0.0),
    );
    let pylon_hp_before = app.world().get::<Health>(pylons[0]).unwrap().current
        + app.world().get::<Shield>(pylons[0]).unwrap().current;
    step_ticks(&mut app, 30);
    let pylon_hp_after = app.world().get::<Health>(pylons[0]).unwrap().current
        + app.world().get::<Shield>(pylons[0]).unwrap().current;
    assert!(
        pylon_hp_after < pylon_hp_before,
        "Allied FleetUnit must target and damage live Shield Pylons instead of invulnerable Boss"
    );
    app.world_mut().despawn(frigate);

    // 5. Destroy all 3 Shield Pylons -> Lockdown ends permanently, shield stripped, Boss vulnerable
    for &p_ent in &pylons {
        app.world_mut().get_mut::<Health>(p_ent).unwrap().current = 0.0;
    }
    step_ticks(&mut app, 1);
    let boss_unlocked = *app.world().get::<Boss>(boss_entity).unwrap();
    assert!(
        boss_unlocked.lockdown_completed && !boss_unlocked.is_invulnerable(),
        "Destroying all 3 Pylons must end Phase 2 Shield Lockdown"
    );
    {
        let msgs = app
            .world()
            .resource::<Messages<BossPylonDestroyedMessage>>();
        let mut cursor = msgs.get_cursor();
        assert_eq!(cursor.read(msgs).count(), 3);
    }
    {
        let msgs = app
            .world()
            .resource::<Messages<BossLockdownBrokenMessage>>();
        let mut cursor = msgs.get_cursor();
        assert_eq!(cursor.read(msgs).count(), 1);
    }

    // 6. Drop HP <= 35% -> Phase 3 Overdrive + radial projectile barrage
    let boss_p3_pos = app.world().get::<Position2D>(boss_entity).unwrap().0;
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = boss_p3_pos + Vec2::new(450.0, 0.0);
        let mut b_hp = app.world_mut().get_mut::<Health>(boss_entity).unwrap();
        b_hp.current = b_hp.max * 0.30;
    }
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world().get::<Boss>(boss_entity).unwrap().phase,
        BossPhase::Phase3Overdrive
    );
    // Step tick-by-tick up to 90 ticks until radial barrage ring spawns
    let mut max_boss_bolts = 0usize;
    for _ in 0..90 {
        step_ticks(&mut app, 1);
        let count = {
            let mut q = app.world_mut().query::<&LaserProjectile>();
            q.iter(app.world())
                .filter(|p| p.owner_entity == Some(boss_entity))
                .count()
        };
        max_boss_bolts = max_boss_bolts.max(count);
        if max_boss_bolts >= prof.radial_barrage_bolts {
            break;
        }
    }
    assert!(
        max_boss_bolts >= prof.radial_barrage_bolts,
        "Phase 3 Overdrive must fire radial projectile barrage (>= {}), got {max_boss_bolts}",
        prof.radial_barrage_bolts
    );

    // 7. Destroy Boss -> BossDefeatedMessage, rewards granted, cargo drops spawned, Boss despawned
    let credits_before = app.world().resource::<PlayerProgression>().credits;
    let scrap_before = app.world().resource::<PlayerProgression>().scrap;
    let xp_before = app.world().resource::<PlayerProgression>().xp;

    app.world_mut()
        .get_mut::<Health>(boss_entity)
        .unwrap()
        .current = 0.0;
    step_ticks(&mut app, 2);

    assert!(
        app.world().get::<Boss>(boss_entity).is_none(),
        "Destroyed Boss must despawn"
    );
    let prog = *app.world().resource::<PlayerProgression>();
    assert_eq!(prog.credits, credits_before + prof.credits_reward);
    assert_eq!(prog.scrap, scrap_before + prof.scrap_reward);
    assert_eq!(prog.xp, xp_before + prof.xp_reward);

    {
        let msgs = app.world().resource::<Messages<BossDefeatedMessage>>();
        let mut cursor = msgs.get_cursor();
        let defeated: Vec<_> = cursor.read(msgs).collect();
        assert_eq!(defeated.len(), 1);
        assert_eq!(defeated[0].profile, BossProfileId::AmberOverseer);
    }

    let cargo_drops = {
        let mut q = app.world_mut().query::<&LootPickup>();
        q.iter(app.world())
            .filter(|l| l.kind == LootKind::CargoDrop)
            .count()
    };
    assert!(
        cargo_drops >= prof.cargo_drop_count,
        "Defeating Boss must spawn {} cargo drops, got {cargo_drops}",
        prof.cargo_drop_count
    );
}

#[test]
fn test_boss_and_pylon_cleanup_on_warp_and_reset() {
    let mut app = build_headless_sim_app(0xA100_0004);

    // 1. Spawn a Boss and push into Phase 2 (3 active Shield Pylons), then warp to AmberBelt
    app.world_mut()
        .write_message(DevCommandMessage::SpawnBoss(Some(
            BossProfileId::AmberOverseer,
        )));
    step_ticks(&mut app, 2);
    let boss_a = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Boss>>();
        q.single(app.world()).unwrap()
    };
    app.world_mut().get_mut::<Health>(boss_a).unwrap().current =
        boss_profile(BossProfileId::AmberOverseer).max_hp * 0.65;
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Boss>>()
            .iter(app.world())
            .count(),
        1
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<BossShieldPylon>>()
            .iter(app.world())
            .count(),
        3
    );

    warp_to_sector(&mut app, SectorId::AmberBelt);
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Boss>>()
            .iter(app.world())
            .count(),
        0,
        "Warping out of sector must despawn active Boss"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<BossShieldPylon>>()
            .iter(app.world())
            .count(),
        0,
        "Warping out of sector must despawn all Shield Pylons"
    );

    // 2. Spawn CrimsonLeviathan in AmberBelt, push to Phase 2, then emit ResetProgressMessage
    app.world_mut()
        .write_message(DevCommandMessage::SpawnBoss(Some(
            BossProfileId::CrimsonLeviathan,
        )));
    step_ticks(&mut app, 2);
    let boss_b = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Boss>>();
        q.single(app.world()).unwrap()
    };
    app.world_mut().get_mut::<Health>(boss_b).unwrap().current =
        boss_profile(BossProfileId::CrimsonLeviathan).max_hp * 0.65;
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<BossShieldPylon>>()
            .iter(app.world())
            .count(),
        3
    );

    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<Boss>>()
            .iter(app.world())
            .count(),
        0,
        "ResetProgressMessage must despawn active Boss"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<BossShieldPylon>>()
            .iter(app.world())
            .count(),
        0,
        "ResetProgressMessage must despawn all Shield Pylons"
    );
}
