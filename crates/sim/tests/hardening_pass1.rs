//! Headless randomized-schedule integration tests for Bugfix & Hardening Spec (Pass 1):
//! 1. No mid-combat equip/hull heal exploit
//! 2. Invulnerable Phase 2 Boss & Stronghold Core projectile/rocket pass-through
//! 3. Stronghold Beam Pylon Shield Modulator & Reactive Thorns parity
//! 4. Stronghold cleanup on boss defeat, Replay Siege non-duplication, pad exclusion, Phase 3 clamp
//! 5. Save/Load mid-raid preservation, Gate Mastery persisted turret shield boost, defender rating parity,
//!    and imported DefenseGate normalization.

mod common;

use bevy::prelude::*;
use domain::boss::{BOSS_PHASE3_HP_THRESHOLD, BossPhase, BossProfileId, boss_profile};
use domain::config::BASE_SAFE_ZONE;
use domain::defense::{DEFENSE_VICTORY_WAVE, TurretKind, turret_shield_mult, turret_stats};
use domain::empire::{DefenseRating, calculate_defender_power, calculate_outpost_defense_rating};
use domain::fleet::{FleetUnitKind, SavedGarrisonUnit};
use domain::industry::{
    ForgeRecipe, SavedSectorStructure, ShipyardOutputMode, ShipyardRecipe, StructureKind,
    sector_asteroid_nodes,
};
use domain::models::{Faction, LaserAmmoType, Position, ShieldModulatorId};
use domain::progression::ShipHullId;
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use domain::stronghold::{AlienTurretKind, alien_turret_stats, stronghold_profile};
use sim::systems::boss::spawn_boss_entity;
use sim::{
    Alien, AlienDefenseTurret, Boss, BossPhaseChangedMessage, BossShieldPylon, Combatant,
    ConquestState, DefensePhase, DefenseWaveState, DevCommandMessage, EmpireOverviewCache, Health,
    HomingRocket, LaserProjectile, LastHitTime, LaunchReplaySiegeMessage, LoadSaveDataMessage,
    MiningHub, NextAlienId, PersistentSectorData, PlaceOutpostStructureMessage, Player,
    PlayerInput, PlayerLoadout, PlayerProgression, Position2D, PurchaseItemMessage,
    PurchaseShipHullMessage, RaiderTarget, SectorRaidState, SectorRegistry,
    SelectShieldModulatorMessage, SelectShipHullMessage, Shield, SimRng, StrongholdCore,
    StrongholdGarrisonMember, StrongholdShieldPylon, ThornsArcMessage, ToggleEquipMessage,
    extract_save_data_from_world,
};

use common::{build_headless_sim_app, step_ticks, warp_to_sector};

#[test]
fn mid_combat_equip_and_hull_swap_blocked_and_no_free_shield_outside_safe_zone() {
    let mut app = build_headless_sim_app(0xA110_0001);

    // Move player outside the Base Safe Zone and grant credits for a shield generator + Bastion hull.
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
    }
    let outside_pos = Vec2::new(2_000.0, 2_000.0);
    let now_secs = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
    {
        let mut q = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut Health, &mut Shield, &mut LastHitTime), With<Player>>();
        let (mut pos, mut hp, mut sh, mut last_hit) = q.single_mut(app.world_mut()).unwrap();
        pos.0 = outside_pos;
        hp.current = 4_000.0;
        sh.current = 1_000.0;
        // Mark as freshly damaged (0.0s elapsed => in combat)
        last_hit.0 = now_secs;
    }

    // Buy shd_1 and Bastion hull while in combat: owned, but NOT auto-equipped/switched in combat.
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_1".to_string(),
    });
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    app.update();

    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(loadout.owns_item("shd_1"));
        assert!(!loadout.is_equipped("shd_1"));
        assert!(loadout.owns_hull(ShipHullId::Bastion));
        assert_eq!(loadout.active_hull, ShipHullId::DartMk1);
    }

    // Attempting ToggleEquip and SelectShipHull while in combat must be rejected.
    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "shd_1".to_string(),
    });
    app.world_mut().write_message(SelectShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    app.update();

    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(!loadout.is_equipped("shd_1"));
        assert_eq!(loadout.active_hull, ShipHullId::DartMk1);
    }

    // Wait > 5.0s out of combat (push LastHitTime back), still outside Base Safe Zone.
    {
        let now = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
        let mut q = app
            .world_mut()
            .query_filtered::<(&mut Health, &mut Shield, &mut LastHitTime), With<Player>>();
        let (mut hp, mut sh, mut last_hit) = q.single_mut(app.world_mut()).unwrap();
        hp.current = 4_000.0;
        sh.current = 1_000.0;
        last_hit.0 = now - 10.0;
    }

    // Equip shd_1 and switch to Bastion outside safe zone: max_hp & max_shield rise,
    // but current HP & current shield MUST NOT receive free flat heal.
    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "shd_1".to_string(),
    });
    app.world_mut().write_message(SelectShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    app.update();

    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(loadout.is_equipped("shd_1"));
        assert_eq!(loadout.active_hull, ShipHullId::Bastion);

        let mut q = app
            .world_mut()
            .query_filtered::<(&Health, &Shield), With<Player>>();
        let (hp, sh) = q.single(app.world()).unwrap();
        assert!(hp.max > 10_000.0);
        assert!(sh.max > 14_000.0);
        assert!(
            hp.current < 4_010.0,
            "current HP must not receive Bastion flat HP heal outside safe zone (got {})",
            hp.current
        );
        assert!(
            sh.current < 1_050.0,
            "current shield must not receive shd_1/Bastion flat shield heal outside safe zone (got {})",
            sh.current
        );
    }
}

#[test]
fn projectiles_and_rockets_pass_through_invulnerable_boss_and_stronghold_core_to_hit_pylon() {
    // Part A: Phase 2 Boss invulnerable body pass-through (LaserProjectile)
    let mut app = build_headless_sim_app(0xA110_0002);
    let boss_pos = Vec2::new(2_500.0, 2_000.0);
    let boss_ent = {
        let mut next_id_copy = *app.world().resource::<NextAlienId>();
        let mut rng_copy = *app.world().resource::<SimRng>();
        let ent = {
            let mut cmds = app.world_mut().commands();
            spawn_boss_entity(
                &mut cmds,
                BossProfileId::AmberOverseer,
                boss_pos,
                &mut next_id_copy,
                &mut rng_copy,
            )
        };
        *app.world_mut().resource_mut::<NextAlienId>() = next_id_copy;
        *app.world_mut().resource_mut::<SimRng>() = rng_copy;
        ent
    };
    app.update();

    // Put Boss into Phase 2 Shield Lockdown with a Shield Pylon directly behind it along +X.
    {
        let mut boss = app.world_mut().get_mut::<Boss>(boss_ent).unwrap();
        boss.phase = BossPhase::Phase2ShieldLockdown;
        boss.lockdown_completed = false;
    }
    let pylon_pos = boss_pos + Vec2::new(175.0, 0.0);
    let pylon_ent = app
        .world_mut()
        .spawn((
            BossShieldPylon {
                boss_entity: boss_ent,
                pylon_index: 0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: 24.0,
                is_targetable: true,
            },
            Position2D(pylon_pos),
            Transform::from_xyz(pylon_pos.x, pylon_pos.y, 5.9),
            Health {
                current: 5_000.0,
                max: 5_000.0,
            },
            Shield {
                current: 2_000.0,
                max: 2_000.0,
            },
        ))
        .id();

    // Fire a player laser and homing rocket from left of the Boss aimed straight through Boss -> Pylon.
    let start_pos = boss_pos - Vec2::new(140.0, 0.0);
    app.world_mut().spawn((
        LaserProjectile {
            faction: Faction::Player,
            owner_entity: None,
            ammo_type: LaserAmmoType::Plasma,
            angle: 0.0,
            speed: 1_200.0,
            traveled: 0.0,
            max_range: 600.0,
            damage: 1_000.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(start_pos),
        Transform::from_xyz(start_pos.x, start_pos.y, 8.0),
    ));
    app.world_mut().spawn((
        HomingRocket {
            faction: Faction::Player,
            angle: 0.0,
            speed: 900.0,
            turn_rate: 4.0,
            damage: 1_500.0,
            remaining_lifetime: 2.0,
            impact_radius: 36.0,
        },
        Position2D(start_pos - Vec2::new(30.0, 0.0)),
        Transform::from_xyz(start_pos.x - 30.0, start_pos.y, 8.0),
    ));

    step_ticks(&mut app, 45);

    let pylon_hp = app.world().get::<Health>(pylon_ent).unwrap().current;
    let pylon_sh = app.world().get::<Shield>(pylon_ent).unwrap().current;
    assert!(
        pylon_hp < 5_000.0 || pylon_sh < 2_000.0,
        "Laser & rocket must pass through invulnerable Phase 2 Boss to hit orbiting Pylon"
    );

    // Part B: Shield-locked Stronghold Core pass-through
    let mut sh_app = build_headless_sim_app(0xA110_0003);
    warp_to_sector(&mut sh_app, SectorId::AmberBelt);
    let core_pos = {
        let mut q = sh_app
            .world_mut()
            .query_filtered::<&Position2D, With<StrongholdCore>>();
        q.single(sh_app.world()).unwrap().0
    };
    let (sh_pylon_ent, sh_pylon_pos) = {
        let mut q = sh_app
            .world_mut()
            .query_filtered::<(Entity, &Position2D), With<StrongholdShieldPylon>>();
        let (e, p) = q.iter(sh_app.world()).next().unwrap();
        (e, p.0)
    };
    let dir = (sh_pylon_pos - core_pos).normalize();
    let shot_origin = core_pos - dir * 120.0;
    let shot_angle = dir.y.atan2(dir.x);
    let initial_pylon_sh = sh_app.world().get::<Shield>(sh_pylon_ent).unwrap().current;

    sh_app.world_mut().spawn((
        LaserProjectile {
            faction: Faction::Player,
            owner_entity: None,
            ammo_type: LaserAmmoType::Plasma,
            angle: shot_angle,
            speed: 1_400.0,
            traveled: 0.0,
            max_range: 600.0,
            damage: 1_200.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(shot_origin),
        Transform::from_xyz(shot_origin.x, shot_origin.y, 8.0),
    ));

    step_ticks(&mut sh_app, 30);
    let after_pylon_sh = sh_app.world().get::<Shield>(sh_pylon_ent).unwrap().current;
    assert!(
        after_pylon_sh < initial_pylon_sh,
        "Laser fired through invulnerable Stronghold Core must pass through and hit Shield Pylon"
    );
}

#[test]
fn stronghold_beam_pylon_respects_bulwark_absorption_and_reactive_thorns() {
    // 1. Bulwark: 80% shield absorption -> only 20% hull bleed
    let mut app = build_headless_sim_app(0xA110_0004);
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Unlock and select Bulwark (in out-of-combat state)
    {
        let mut loadout = app.world_mut().resource_mut::<PlayerLoadout>();
        loadout
            .unlocked_shield_modulators
            .push(ShieldModulatorId::Bulwark);
        loadout
            .unlocked_shield_modulators
            .push(ShieldModulatorId::Reactive);
    }
    app.world_mut().write_message(SelectShieldModulatorMessage {
        modulator: ShieldModulatorId::Bulwark,
    });
    app.update();

    // Find a BeamPylon, despawn all other enemies/turrets so only this BeamPylon fires at player.
    let (beam_ent, beam_pos) = {
        let mut q = app
            .world_mut()
            .query::<(Entity, &AlienDefenseTurret, &Position2D)>();
        q.iter(app.world())
            .find(|(_, t, _)| t.kind == AlienTurretKind::BeamPylon)
            .map(|(e, _, p)| (e, p.0))
            .expect("AmberBelt stronghold must have a BeamPylon")
    };
    let to_despawn: Vec<Entity> = {
        let mut q1 = app.world_mut().query_filtered::<Entity, With<Alien>>();
        let mut list: Vec<Entity> = q1.iter(app.world()).collect();
        let mut q2 = app
            .world_mut()
            .query_filtered::<Entity, With<AlienDefenseTurret>>();
        list.extend(q2.iter(app.world()).filter(|&e| e != beam_ent));
        list
    };
    for e in to_despawn {
        app.world_mut().entity_mut(e).despawn();
    }

    // Place player close to BeamPylon (160px, closer than any other stronghold structure)
    // and reset turret cooldown to fire immediately.
    {
        let mut q = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut Health, &mut Shield), With<Player>>();
        let (mut pos, mut hp, mut sh) = q.single_mut(app.world_mut()).unwrap();
        let prof = stronghold_profile(SectorId::AmberBelt).unwrap();
        let outward = (beam_pos - Vec2::new(prof.position.x, prof.position.y)).normalize();
        pos.0 = beam_pos + outward * 160.0;
        hp.current = hp.max;
        sh.current = sh.max;
    }
    app.world_mut()
        .get_mut::<AlienDefenseTurret>(beam_ent)
        .unwrap()
        .fire_cooldown = 0.0;

    let (hp_before, sh_before) = {
        let mut q = app
            .world_mut()
            .query_filtered::<(&Health, &Shield), With<Player>>();
        let (hp, sh) = q.single(app.world()).unwrap();
        (hp.current, sh.current)
    };
    step_ticks(&mut app, 2);
    let (hp_after, sh_after) = {
        let mut q = app
            .world_mut()
            .query_filtered::<(&Health, &Shield), With<Player>>();
        let (hp, sh) = q.single(app.world()).unwrap();
        (hp.current, sh.current)
    };

    let beam_dmg = alien_turret_stats(AlienTurretKind::BeamPylon).damage;
    let hp_lost = hp_before - hp_after;
    let sh_lost = sh_before - sh_after;
    assert!(
        (sh_lost - beam_dmg * 0.80).abs() < 1.0,
        "Bulwark should absorb 80% ({}), got {}",
        beam_dmg * 0.80,
        sh_lost
    );
    assert!(
        (hp_lost - beam_dmg * 0.20).abs() < 1.0,
        "Bulwark hull bleed should be 20% ({}), got {}",
        beam_dmg * 0.20,
        hp_lost
    );

    // 2. Reactive: triggers Thorns arc against the attacking BeamPylon
    {
        let now = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
        let mut q = app
            .world_mut()
            .query_filtered::<&mut LastHitTime, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = now - 10.0;
    }
    app.world_mut().write_message(SelectShieldModulatorMessage {
        modulator: ShieldModulatorId::Reactive,
    });
    app.update();

    let pylon_sh_before = app.world().get::<Shield>(beam_ent).unwrap().current;
    app.world_mut()
        .get_mut::<AlienDefenseTurret>(beam_ent)
        .unwrap()
        .fire_cooldown = 0.0;

    step_ticks(&mut app, 2);

    let pylon_sh_after = app.world().get::<Shield>(beam_ent).unwrap().current;
    assert!(
        pylon_sh_after < pylon_sh_before,
        "Reactive Thorns must damage attacking BeamPylon"
    );
    let thorns_events: usize = app.world().resource::<Messages<ThornsArcMessage>>().len();
    assert!(
        thorns_events > 0 || pylon_sh_after < pylon_sh_before,
        "Reactive Thorns retaliation should fire against BeamPylon"
    );
}

#[test]
fn stronghold_cleanup_replay_non_duplication_pad_exclusion_and_boss_phase3_clamp() {
    let mut app = build_headless_sim_app(0xA110_0005);
    warp_to_sector(&mut app, SectorId::AmberBelt);

    let prof = stronghold_profile(SectorId::AmberBelt).unwrap();
    let expected_turrets = prof.turret_count;

    // Trigger garrison scramble & destroy pylons + core to spawn AmberOverseer Boss
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Health, With<StrongholdShieldPylon>>();
        for mut hp in q.iter_mut(app.world_mut()) {
            hp.current = 0.0;
        }
    }
    step_ticks(&mut app, 3);
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Health, With<StrongholdCore>>();
        for mut hp in q.iter_mut(app.world_mut()) {
            hp.current = 0.0;
        }
    }
    step_ticks(&mut app, 3);

    // Boss is live; verify turrets are still standing before boss defeat.
    let boss_ent = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Boss>>();
        q.single(app.world()).expect("Stronghold boss must spawn")
    };
    let turrets_before = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<AlienDefenseTurret>>();
        q.iter(app.world()).count()
    };
    assert_eq!(turrets_before, expected_turrets);

    // Test Phase 2 unlocked -> Phase 3 Overdrive burst clamping:
    // Put boss into Phase 2 with lockdown_completed = true, then fire a massive 1_000_000 DMG laser!
    let boss_pos = app.world().get::<Position2D>(boss_ent).unwrap().0;
    let boss_max_hp = boss_profile(BossProfileId::AmberOverseer).max_hp;
    {
        let mut boss = app.world_mut().get_mut::<Boss>(boss_ent).unwrap();
        boss.phase = BossPhase::Phase2ShieldLockdown;
        boss.lockdown_completed = true;
        app.world_mut().get_mut::<Shield>(boss_ent).unwrap().current = 0.0;
        app.world_mut().get_mut::<Health>(boss_ent).unwrap().current = boss_max_hp * 0.65;
    }
    app.world_mut().spawn((
        LaserProjectile {
            faction: Faction::Player,
            owner_entity: None,
            ammo_type: LaserAmmoType::Plasma,
            angle: 0.0,
            speed: 1_000.0,
            traveled: 0.0,
            max_range: 400.0,
            damage: 1_000_000.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(boss_pos - Vec2::new(20.0, 0.0)),
        Transform::from_xyz(boss_pos.x - 20.0, boss_pos.y, 8.0),
    ));

    let mut emitted_p3 = false;
    for _ in 0..3 {
        app.update();
        let mut phase_cursor = app
            .world()
            .resource::<Messages<BossPhaseChangedMessage>>()
            .get_cursor();
        if phase_cursor
            .read(app.world().resource::<Messages<BossPhaseChangedMessage>>())
            .any(|m| m.phase == BossPhase::Phase3Overdrive)
        {
            emitted_p3 = true;
        }
    }

    // Boss MUST still be alive at >= 35% HP and in Phase 3 Overdrive (never skipped straight to 0 HP!)
    let boss_hp = app.world().get::<Health>(boss_ent).unwrap().current;
    let boss_phase = app.world().get::<Boss>(boss_ent).unwrap().phase;
    assert_eq!(boss_phase, BossPhase::Phase3Overdrive);
    assert!(
        boss_hp >= boss_max_hp * BOSS_PHASE3_HP_THRESHOLD - 1.0,
        "Boss HP must clamp at 35% into Phase 3 Overdrive (got {boss_hp})"
    );
    assert!(
        emitted_p3,
        "BossPhaseChangedMessage(Phase3Overdrive) must be emitted"
    );

    // Now finish the Boss -> AmberBelt liberated & ALL surviving turrets/garrison must despawn!
    app.world_mut().get_mut::<Health>(boss_ent).unwrap().current = 0.0;
    step_ticks(&mut app, 3);

    assert!(
        app.world()
            .resource::<ConquestState>()
            .is_liberated(SectorId::AmberBelt)
    );
    let remaining_turrets = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<AlienDefenseTurret>>();
        q.iter(app.world()).count()
    };
    let remaining_garrison = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<StrongholdGarrisonMember>>();
        q.iter(app.world()).count()
    };
    assert_eq!(
        remaining_turrets, 0,
        "All hostile turrets must despawn on boss defeat"
    );
    assert_eq!(
        remaining_garrison, 0,
        "All stronghold garrison must despawn on boss defeat"
    );

    // Post-liberation outpost placement on the Stronghold pad MUST still be rejected!
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
        prog.ore = 500;
    }
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: Vec2::new(prof.position.x, prof.position.y),
    });
    app.update();
    let hubs_placed = {
        let mut q = app.world_mut().query_filtered::<Entity, With<MiningHub>>();
        q.iter(app.world()).count()
    };
    assert_eq!(
        hubs_placed, 0,
        "Outpost placement on Stronghold pad must be rejected even post-liberation"
    );

    // Launch Replay Siege -> must spawn exactly `expected_turrets` (never duplicated)
    app.world_mut().write_message(LaunchReplaySiegeMessage {
        sector: SectorId::AmberBelt,
    });
    app.update();
    let replay_turrets = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, With<AlienDefenseTurret>>();
        q.iter(app.world()).count()
    };
    assert_eq!(replay_turrets, expected_turrets);
}

#[test]
fn save_load_preserves_mid_raid_mastery_boosts_persisted_turrets_and_defender_rating_matches() {
    let mut app = build_headless_sim_app(0xA110_0006);
    warp_to_sector(&mut app, SectorId::AmberBelt);

    // Place a Mining Hub in AmberBelt and trigger a live outpost raid
    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 120.0, asteroid.y);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
    }
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    app.update();

    // Push AmberBelt raid threat to 100% so a live raiding wave spawns
    app.world_mut()
        .resource_mut::<SectorRaidState>()
        .sectors
        .entry(SectorId::AmberBelt)
        .or_default()
        .threat = 100.0;
    step_ticks(&mut app, 2);

    let live_raiders_before = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Health, (With<Alien>, With<RaiderTarget>)>();
        q.iter(app.world()).filter(|hp| hp.current > 0.0).count()
    };
    assert!(
        live_raiders_before > 0,
        "Live outpost raid must have spawned"
    );

    // Extract save mid-raid, encode -> decode -> reload
    let saved = extract_save_data_from_world(app.world_mut()).expect("save snapshot");
    assert_eq!(
        saved.offscreen_raids.len(),
        1,
        "Active live raid must be demoted into persisted offscreen_raids on save"
    );
    assert_eq!(
        saved.offscreen_raids[0].remaining_raiders,
        live_raiders_before
    );

    let raw = encode_save(&saved, 1_000).unwrap();
    let decoded = decode_and_validate_save(&raw).unwrap();

    // Dirty PlayerInput before load to verify transient flags are cleared on load
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.fire_primary = true;
        input.dash_pressed = true;
        input.autopilot_suspended = true;
    }
    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    app.update();

    let input_after = *app.world().resource::<PlayerInput>();
    assert!(!input_after.fire_primary);
    assert!(!input_after.dash_pressed);
    assert!(!input_after.autopilot_suspended);

    let live_raiders_after = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Health, (With<Alien>, With<RaiderTarget>)>();
        q.iter(app.world()).filter(|hp| hp.current > 0.0).count()
    };
    assert_eq!(
        live_raiders_after, live_raiders_before,
        "Reloading save mid-raid must immediately promote the raid back into live raiders"
    );

    // Now test Gate Mastery boosting persisted open-sector turret shields & defender-power parity
    let base_turret_sh = turret_stats(TurretKind::FlakBattery).shield;
    let mastery_turret_sh = base_turret_sh * turret_shield_mult(true);
    {
        let mut reg = app.world_mut().resource_mut::<SectorRegistry>();
        reg.sectors.insert(
            SectorId::CrimsonRift,
            PersistentSectorData {
                structures: vec![
                    SavedSectorStructure {
                        structure_id: 501,
                        kind: StructureKind::MiningHub,
                        position: Position::new(1_500.0, 1_500.0),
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
                    },
                    SavedSectorStructure {
                        structure_id: 502,
                        kind: StructureKind::Turret(TurretKind::FlakBattery),
                        position: Position::new(1_600.0, 1_500.0),
                        hp: 4_500.0,
                        shield: base_turret_sh,
                        tier: 1,
                        parent_hub_id: 0,
                        forge_recipe: ForgeRecipe::default(),
                        shipyard_recipe: ShipyardRecipe::default(),
                        paused: false,
                        output_mode: ShipyardOutputMode::default(),
                        cycle_progress: 0.0,
                        ore_remainder: 0.0,
                    },
                ],
                last_sim_elapsed_secs: 0.0,
                out_of_combat_secs: 0.0,
                // Unbound sector garrison (hub_id == 0) + sector sweepers
                garrison_units: vec![
                    SavedGarrisonUnit {
                        kind: FleetUnitKind::SiegeFrigate,
                        hp: 8_500.0,
                        shield: 6_500.0,
                        hub_id: 0,
                    };
                    5
                ],
                sweep_order: Default::default(),
                sweep_units: vec![
                    domain::save::SavedFleetUnit {
                        kind: FleetUnitKind::SiegeFrigate,
                        hp: 8_500.0,
                        shield: 6_500.0,
                    };
                    2
                ],
                reinforce_cooldown_secs: 0.0,
                low_reserve_alert_cooldown: 0.0,
            },
        );
    }

    // Refresh Empire Overview cache (step 0.55s) and verify CrimsonRift hub counts unbound garrison + sweepers!
    step_ticks(&mut app, 35);
    {
        let cache = app.world().resource::<EmpireOverviewCache>();
        let cr_outpost = cache
            .outposts
            .iter()
            .find(|o| o.sector == SectorId::CrimsonRift && o.hub_id == 501)
            .expect("CrimsonRift outpost snapshot must exist");
        assert_eq!(
            cr_outpost.frigates, 7,
            "5 unbound garrison + 2 sweepers = 7 frigates"
        );
        let expected_power = calculate_defender_power(0, 0, 7, 1, false);
        assert_eq!(
            cr_outpost.defense_rating,
            calculate_outpost_defense_rating(
                SectorId::CrimsonRift,
                expected_power,
                1.0,
                false,
                false
            )
        );
        assert_eq!(cr_outpost.defense_rating, DefenseRating::Fortified);
    }

    // Unlock Galaxy Gate Mastery for the first time by clearing Wave 10 in DefenseGate
    warp_to_sector(&mut app, SectorId::FrontierBay);
    warp_to_sector(&mut app, SectorId::DefenseGate);
    app.world_mut()
        .write_message(DevCommandMessage::SkipToDefenseWave10);
    app.update();
    {
        let mut def = app.world_mut().resource_mut::<DefenseWaveState>();
        def.wave_number = DEFENSE_VICTORY_WAVE;
        def.phase = DefensePhase::Combat;
        def.enemies_remaining_to_spawn.clear();
        def.defense_gate_clears = 0;
        def.victory_claimed_this_run = false;
    }
    step_ticks(&mut app, 2);

    // Persisted CrimsonRift turret shield MUST be boosted by +15% to mastery_turret_sh
    let reg = app.world().resource::<SectorRegistry>();
    let cr_turret = reg
        .sectors
        .get(&SectorId::CrimsonRift)
        .unwrap()
        .structures
        .iter()
        .find(|s| s.structure_id == 502)
        .unwrap();
    assert!(
        (cr_turret.shield - mastery_turret_sh).abs() < 1e-2,
        "Unlocking Gate Mastery must boost persisted open-sector turret shield to {mastery_turret_sh}, got {}",
        cr_turret.shield
    );

    // Verify an imported DefenseGate save normalizes cleanly to FrontierBay Base Safe Zone
    let mut dg_save = extract_save_data_from_world(app.world_mut()).unwrap();
    dg_save.sector = SectorId::DefenseGate;
    dg_save.player_pos = Position::new(1_600.0, 1_200.0);
    let dg_decoded = decode_and_validate_save(&encode_save(&dg_save, 2_000).unwrap()).unwrap();
    assert_eq!(dg_decoded.sector, SectorId::FrontierBay);
    assert_eq!(dg_decoded.player_pos, BASE_SAFE_ZONE.center());
}
