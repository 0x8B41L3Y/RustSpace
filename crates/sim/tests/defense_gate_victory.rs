//! Headless integration tests for Galaxy Defense Gate Victory:
//! Wave 10 Galaxy Gate Warden boss finale, Extract vs Continue Endless,
//! Permanent Mastery (+15% Turret DMG/Shield & +15% Fleet DMG active/off-screen parity),
//! and Save v4 / Reset handling.

mod common;

use bevy::prelude::*;
use common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::boss::BossProfileId;
use domain::config::BASE_SAFE_ZONE;
use domain::defense::{
    GATE_VICTORY_CREDITS, GATE_VICTORY_ORE, GATE_VICTORY_ROCKETS, GATE_VICTORY_SCRAP, TurretKind,
    WARP_CORE_POSITION, turret_shield_mult, turret_stats, wave_clear_reward,
};
use domain::empire::calculate_defender_power;
use domain::fleet::FleetUnitKind;
use domain::industry::{
    ForgeRecipe, ShipyardOutputMode, ShipyardRecipe, StructureKind, sector_asteroid_nodes,
};
use domain::models::{AlienType, Faction, Position};
use domain::save::{
    SAVE_FORMAT_VERSION, SaveValidationError, decode_and_validate_save, encode_save,
};
use domain::sector::SectorId;
use sim::{
    ActiveOffscreenRaid, ActiveSector, Alien, AmmoStock, Boss, BossShieldPylon,
    ContinueDefenseEndlessMessage, DefenseGateVictoryMessage, DefensePhase, DefenseTurret,
    DefenseWaveStartedMessage, DefenseWaveState, DevCommandMessage, ExtractDefenseGateMessage,
    FleetUnit, Health, LaserProjectile, LoadSaveDataMessage, PersistentSectorData,
    PlaceTurretMessage, Player, PlayerProgression, Position2D, RecruitFleetUnitMessage,
    ResetProgressMessage, SectorRaidState, SectorRegistry, Shield, StartDefenseWaveEarlyMessage,
    WarpCore, extract_save_data_from_world, to_bevy_vec2,
};

fn clear_all_regular_aliens_and_queue(app: &mut App) {
    app.world_mut()
        .resource_mut::<DefenseWaveState>()
        .enemies_remaining_to_spawn
        .clear();
    let mut aq = app.world_mut().query_filtered::<&mut Health, With<Alien>>();
    for mut hp in aq.iter_mut(app.world_mut()) {
        hp.current = 0.0;
    }
}

fn reach_wave_10_victory(app: &mut App) {
    app.world_mut()
        .write_message(DevCommandMessage::SkipToDefenseWave10);
    step_ticks(app, 2);
    assert_eq!(app.world().resource::<DefenseWaveState>().wave_number, 10);

    app.world_mut().write_message(StartDefenseWaveEarlyMessage);
    step_ticks(app, 2);

    clear_all_regular_aliens_and_queue(app);
    step_ticks(app, 2);

    // Trigger Phase 2 Shield Lockdown
    {
        let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
        let (_, mut hp) = bq
            .single_mut(app.world_mut())
            .expect("Warden Boss must exist");
        hp.current = hp.max * 0.65;
    }
    step_ticks(app, 2);
    clear_all_regular_aliens_and_queue(app);

    // Shatter all 3 Shield Pylons
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Health, With<BossShieldPylon>>();
        for mut php in pq.iter_mut(app.world_mut()) {
            php.current = 0.0;
        }
    }
    step_ticks(app, 2);

    // Destroy Boss and any Phase 3 Mites
    {
        let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
        for (_, mut hp) in bq.iter_mut(app.world_mut()) {
            hp.current = 0.0;
        }
    }
    clear_all_regular_aliens_and_queue(app);
    step_ticks(app, 3);
}

#[test]
fn wave_10_warden_boss_spawn_and_boss_aware_victory() {
    let mut app = build_headless_sim_app(0x1010_B055);
    warp_to_sector(&mut app, SectorId::DefenseGate);

    // Fund base resources and record pre-Wave-10 baseline
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 10_000;
        prog.scrap = 50;
        prog.ore = 100;
    }
    let start_rockets = app.world().resource::<AmmoStock>().rockets;

    app.world_mut()
        .write_message(DevCommandMessage::SkipToDefenseWave10);
    step_ticks(&mut app, 2);

    {
        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(ds.wave_number, 10);
        assert!(!ds.endless_mode);
        assert!(matches!(ds.phase, DefensePhase::Prep { .. }));
    }

    // Start Wave 10 immediately
    app.world_mut().write_message(StartDefenseWaveEarlyMessage);
    step_ticks(&mut app, 2);

    {
        let started = app
            .world()
            .resource::<Messages<DefenseWaveStartedMessage>>();
        let mut cursor = started.get_cursor();
        assert!(cursor.read(started).any(|m| m.wave == 10));
    }

    // GalaxyGateWarden must spawn at North Rift alongside Wave 10 escort enemies
    let boss_count = {
        let mut bq = app.world_mut().query::<&Boss>();
        let bosses: Vec<_> = bq.iter(app.world()).collect();
        assert_eq!(bosses.len(), 1);
        assert_eq!(bosses[0].profile, BossProfileId::GalaxyGateWarden);
        bosses.len()
    };
    assert_eq!(boss_count, 1);

    // Destroying all regular aliens while Boss is alive MUST NOT clear Wave 10
    clear_all_regular_aliens_and_queue(&mut app);
    step_ticks(&mut app, 5);
    assert_eq!(
        app.world().resource::<DefenseWaveState>().phase,
        DefensePhase::Combat,
        "Wave 10 must stay in Combat while Galaxy Gate Warden lives"
    );

    // Drop Warden below 70% to trigger Phase 2 Shield Lockdown + 3 Pylons
    {
        let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
        let (_, mut hp) = bq.single_mut(app.world_mut()).unwrap();
        hp.current = hp.max * 0.60;
    }
    step_ticks(&mut app, 2);
    clear_all_regular_aliens_and_queue(&mut app);
    step_ticks(&mut app, 2);

    let pylon_count = {
        let mut pq = app.world_mut().query::<&BossShieldPylon>();
        pq.iter(app.world()).count()
    };
    assert_eq!(pylon_count, 3, "Phase 2 must spawn 3 Shield Pylons");
    assert_eq!(
        app.world().resource::<DefenseWaveState>().phase,
        DefensePhase::Combat
    );

    // Destroy all 3 Shield Pylons, then destroy the Boss
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Health, With<BossShieldPylon>>();
        for mut php in pq.iter_mut(app.world_mut()) {
            php.current = 0.0;
        }
    }
    step_ticks(&mut app, 2);

    {
        let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
        for (_, mut hp) in bq.iter_mut(app.world_mut()) {
            hp.current = 0.0;
        }
    }
    clear_all_regular_aliens_and_queue(&mut app);
    let mut captured_victory: Option<DefenseGateVictoryMessage> = None;
    for _ in 0..4 {
        app.update();
        let victory_events = app
            .world()
            .resource::<Messages<DefenseGateVictoryMessage>>();
        let mut cursor = victory_events.get_cursor();
        if let Some(msg) = cursor.read(victory_events).next().copied() {
            captured_victory = Some(msg);
            break;
        }
    }

    let ds = app.world().resource::<DefenseWaveState>();
    assert_eq!(ds.phase, DefensePhase::Victory);
    assert!(ds.highest_wave_cleared >= 10);
    assert_eq!(ds.defense_gate_clears, 1);
    assert!(ds.has_mastery());

    let (w10_c, w10_s, w10_r) = wave_clear_reward(10);
    let prog = app.world().resource::<PlayerProgression>();
    // Boss kill also awards boss rewards, so totals are >= starting + wave 10 + gate victory bonus
    assert!(prog.credits >= 10_000 + w10_c + GATE_VICTORY_CREDITS);
    assert!(prog.scrap >= 50 + w10_s + GATE_VICTORY_SCRAP);
    assert_eq!(prog.ore, 100 + GATE_VICTORY_ORE);

    let ammo = app.world().resource::<AmmoStock>();
    let expected_rockets =
        (start_rockets + w10_r + GATE_VICTORY_ROCKETS).min(ammo.rockets_capacity);
    assert_eq!(ammo.rockets, expected_rockets);

    let msg = captured_victory.expect("DefenseGateVictoryMessage must be emitted");
    assert!(msg.first_time_mastery);
    assert_eq!(msg.total_clears, 1);
    assert_eq!(msg.credits, GATE_VICTORY_CREDITS);
    assert_eq!(msg.scrap, GATE_VICTORY_SCRAP);
    assert_eq!(msg.ore, GATE_VICTORY_ORE);
    assert_eq!(msg.rockets, GATE_VICTORY_ROCKETS);
}

#[test]
fn victory_extract_continue_endless_and_core_loss_flows() {
    // 1. Extract flow: preserves rewards, Mastery, and FlagshipWing; cleans arena back to FrontierBay
    {
        let mut app = build_headless_sim_app(0xE07A_C701);
        {
            let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
            prog.credits = 50_000;
            prog.scrap = 100;
        }
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
        step_ticks(&mut app, 2);

        warp_to_sector(&mut app, SectorId::DefenseGate);
        let core = to_bevy_vec2(WARP_CORE_POSITION);
        app.world_mut().write_message(PlaceTurretMessage {
            kind: TurretKind::FlakBattery,
            position: core + Vec2::new(200.0, 0.0),
        });
        step_ticks(&mut app, 2);

        reach_wave_10_victory(&mut app);
        assert_eq!(
            app.world().resource::<DefenseWaveState>().phase,
            DefensePhase::Victory
        );

        let credits_before_extract = app.world().resource::<PlayerProgression>().credits;

        app.world_mut().write_message(ExtractDefenseGateMessage);
        step_ticks(&mut app, 2);

        assert_eq!(
            app.world().resource::<ActiveSector>().current,
            SectorId::FrontierBay
        );
        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(ds.phase, DefensePhase::Inactive);
        assert!(!ds.active);
        assert_eq!(ds.defense_gate_clears, 1);
        assert!(ds.has_mastery());
        assert_eq!(
            app.world().resource::<PlayerProgression>().credits,
            credits_before_extract
        );

        // Player & FlagshipWing safely back in Frontier Bay Safe Zone with full shields; arena entities despawned
        let p_pos = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>()
            .single(app.world())
            .unwrap()
            .0;
        assert!(p_pos.distance(to_bevy_vec2(BASE_SAFE_ZONE.center())) < 5.0);

        let wing_count = app
            .world_mut()
            .query::<&FleetUnit>()
            .iter(app.world())
            .count();
        assert_eq!(wing_count, 1);

        let turret_count = app
            .world_mut()
            .query::<&DefenseTurret>()
            .iter(app.world())
            .count();
        let core_count = app
            .world_mut()
            .query::<&WarpCore>()
            .iter(app.world())
            .count();
        assert_eq!(turret_count, 0);
        assert_eq!(core_count, 0);
    }

    // 2. Continue Endless flow: enters Wave 11 Prep, never re-triggers Victory on Wave 11 or Wave 20
    {
        let mut app = build_headless_sim_app(0xE0D1_E550);
        warp_to_sector(&mut app, SectorId::DefenseGate);
        reach_wave_10_victory(&mut app);

        app.world_mut().write_message(ContinueDefenseEndlessMessage);
        step_ticks(&mut app, 2);

        {
            let ds = app.world().resource::<DefenseWaveState>();
            assert!(ds.endless_mode);
            assert_eq!(ds.wave_number, 11);
            assert!(matches!(ds.phase, DefensePhase::Prep { .. }));
            assert_eq!(ds.defense_gate_clears, 1);
        }

        // Start & clear Wave 11 -> moves to Wave 12 Prep without re-triggering Victory
        app.world_mut().write_message(StartDefenseWaveEarlyMessage);
        step_ticks(&mut app, 2);
        clear_all_regular_aliens_and_queue(&mut app);
        step_ticks(&mut app, 3);
        {
            let ds = app.world().resource::<DefenseWaveState>();
            assert_eq!(ds.wave_number, 12);
            assert!(matches!(ds.phase, DefensePhase::Prep { .. }));
            assert_eq!(ds.defense_gate_clears, 1);
        }

        // Jump to Wave 20 in Endless mode -> spawns scaled GalaxyGateWarden, clears into Wave 21 Prep
        {
            let mut ds = app.world_mut().resource_mut::<DefenseWaveState>();
            ds.wave_number = 20;
            ds.phase = DefensePhase::Prep {
                remaining_secs: 5.0,
            };
        }
        app.world_mut().write_message(StartDefenseWaveEarlyMessage);
        step_ticks(&mut app, 2);

        let warden_max_hp = {
            let mut bq = app.world_mut().query::<(&Boss, &Health)>();
            let (b, hp) = bq.single(app.world()).expect("Wave 20 Warden must spawn");
            assert_eq!(b.profile, BossProfileId::GalaxyGateWarden);
            hp.max
        };
        let base_warden_hp = domain::boss::boss_profile(BossProfileId::GalaxyGateWarden).max_hp;
        assert!(
            warden_max_hp > base_warden_hp * 1.25,
            "Wave 20 Endless Warden must be scaled above base HP"
        );

        clear_all_regular_aliens_and_queue(&mut app);
        {
            let mut bq = app.world_mut().query::<(&Boss, &mut Health)>();
            for (_, mut hp) in bq.iter_mut(app.world_mut()) {
                hp.current = 0.0;
            }
        }
        step_ticks(&mut app, 3);

        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(ds.wave_number, 21);
        assert!(matches!(ds.phase, DefensePhase::Prep { .. }));
        assert_eq!(ds.defense_gate_clears, 1);
    }

    // 3. Warp Core destroyed during Wave 10 Boss -> evacuates cleanly, zero Mastery/Victory awarded
    {
        let mut app = build_headless_sim_app(0xC04E_0010);
        warp_to_sector(&mut app, SectorId::DefenseGate);
        app.world_mut()
            .write_message(DevCommandMessage::SkipToDefenseWave10);
        step_ticks(&mut app, 2);
        app.world_mut().write_message(StartDefenseWaveEarlyMessage);
        step_ticks(&mut app, 2);

        // Destroy WarpCore while Boss is alive
        {
            let mut cq = app
                .world_mut()
                .query_filtered::<&mut Health, With<WarpCore>>();
            cq.single_mut(app.world_mut()).unwrap().current = 0.0;
        }
        step_ticks(&mut app, 2);

        assert_eq!(
            app.world().resource::<ActiveSector>().current,
            SectorId::FrontierBay
        );
        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(ds.defense_gate_clears, 0);
        assert!(!ds.has_mastery());
        assert_eq!(
            app.world_mut().query::<&Boss>().iter(app.world()).count(),
            0
        );
        assert_eq!(
            app.world_mut()
                .query::<&BossShieldPylon>()
                .iter(app.world())
                .count(),
            0
        );
    }
}

#[test]
fn permanent_mastery_active_and_offscreen_parity() {
    let measure_turret_and_fleet = |mastery_clears: u32| -> (f32, f32, f32) {
        let mut app = build_headless_sim_app(0xAA57_E410 + mastery_clears as u64);
        {
            let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
            prog.credits = 200_000;
            prog.scrap = 500;
        }
        app.world_mut()
            .resource_mut::<DefenseWaveState>()
            .defense_gate_clears = mastery_clears;

        // Spawn a target Alien near FrontierBay spawn, recruit 1 Vanguard, measure its shot damage
        let p_pos = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>()
            .single(app.world())
            .unwrap()
            .0;
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
        step_ticks(&mut app, 2);

        // Move FrontierBay alien out of the way, spawn a fresh target near fleet unit inside engage range
        let fleet_pos = app
            .world_mut()
            .query_filtered::<&Position2D, With<FleetUnit>>()
            .single(app.world())
            .unwrap()
            .0;
        app.world_mut().spawn((
            sim::SectorScoped,
            Alien {
                id: 99_999,
                alien_type: AlienType::Juggernaut,
                behavior: domain::models::AlienBehavior::Chasing,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            sim::Combatant {
                faction: Faction::Enemy,
                hit_radius: 26.0,
                is_targetable: true,
            },
            Position2D(fleet_pos + Vec2::new(220.0, 0.0)),
            Transform::default(),
            Health {
                current: 50_000.0,
                max: 50_000.0,
            },
            Shield {
                current: 50_000.0,
                max: 50_000.0,
            },
            sim::CombatDamageTimer::default(),
            sim::FireCooldown(99.0),
            sim::StatusEffects::default(),
        ));

        let mut fleet_dmg = 0.0;
        for _ in 0..90 {
            app.update();
            let mut pq = app.world_mut().query::<&LaserProjectile>();
            if let Some(proj) = pq
                .iter(app.world())
                .find(|pr| pr.faction == Faction::Player)
            {
                fleet_dmg = proj.damage;
                break;
            }
        }
        assert!(fleet_dmg > 0.0, "Fleet unit must fire a test projectile");

        // Now warp to DefenseGate (keeping p_pos check away), place a FlakBattery, check shield & damage
        warp_to_sector(&mut app, SectorId::DefenseGate);
        let core = to_bevy_vec2(WARP_CORE_POSITION);
        let t_pos = core + Vec2::new(210.0, 0.0);
        app.world_mut().write_message(PlaceTurretMessage {
            kind: TurretKind::FlakBattery,
            position: t_pos,
        });
        step_ticks(&mut app, 2);

        let turret_max_shield = app
            .world_mut()
            .query_filtered::<&Shield, With<DefenseTurret>>()
            .single(app.world())
            .unwrap()
            .max;

        app.world_mut().spawn((
            sim::SectorScoped,
            Alien {
                id: 88_888,
                alien_type: AlienType::Juggernaut,
                behavior: domain::models::AlienBehavior::Chasing,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            sim::Combatant {
                faction: Faction::Enemy,
                hit_radius: 26.0,
                is_targetable: true,
            },
            Position2D(t_pos + Vec2::new(200.0, 0.0)),
            Transform::default(),
            Health {
                current: 50_000.0,
                max: 50_000.0,
            },
            Shield {
                current: 50_000.0,
                max: 50_000.0,
            },
            sim::CombatDamageTimer::default(),
            sim::FireCooldown(99.0),
            sim::StatusEffects::default(),
        ));

        let mut turret_dmg = 0.0;
        for _ in 0..90 {
            app.update();
            let mut pq = app.world_mut().query::<&LaserProjectile>();
            if let Some(proj) = pq
                .iter(app.world())
                .find(|pr| pr.faction == Faction::Player)
            {
                turret_dmg = proj.damage;
                break;
            }
        }
        assert!(turret_dmg > 0.0 && p_pos.x.is_finite());

        (turret_max_shield, turret_dmg, fleet_dmg)
    };

    let (base_sh, base_tdmg, base_fdmg) = measure_turret_and_fleet(0);
    let (mast_sh, mast_tdmg, mast_fdmg) = measure_turret_and_fleet(1);

    let base_stats = turret_stats(TurretKind::FlakBattery);
    assert!((base_sh - base_stats.shield).abs() < 1e-2);
    assert!((mast_sh - base_stats.shield * turret_shield_mult(true)).abs() < 1e-2);
    assert!((mast_tdmg - base_tdmg * 1.15).abs() < 1e-2);
    assert!((mast_fdmg - base_fdmg * 1.15).abs() < 1e-2);

    // Off-screen raid resolution parity in headless sim
    let step_offscreen_raid = |clears: u32| -> f32 {
        let mut app = build_headless_sim_app(0x0FF5_0000 + clears as u64);
        app.world_mut()
            .resource_mut::<DefenseWaveState>()
            .defense_gate_clears = clears;
        let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
        app.world_mut()
            .resource_mut::<SectorRegistry>()
            .sectors
            .insert(
                SectorId::AmberBelt,
                PersistentSectorData {
                    structures: vec![
                        domain::industry::SavedSectorStructure {
                            structure_id: 1,
                            kind: StructureKind::MiningHub,
                            position: asteroid,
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
                        domain::industry::SavedSectorStructure {
                            structure_id: 2,
                            kind: StructureKind::Turret(TurretKind::FlakBattery),
                            position: Position::new(asteroid.x + 120.0, asteroid.y),
                            hp: 4_500.0,
                            shield: 2_500.0,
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
                    garrison_units: vec![domain::fleet::SavedGarrisonUnit {
                        kind: FleetUnitKind::SiegeFrigate,
                        hp: 8_500.0,
                        shield: 6_500.0,
                        hub_id: 1,
                    }],
                    ..Default::default()
                },
            );
        app.world_mut()
            .resource_mut::<SectorRaidState>()
            .offscreen_raids
            .push(ActiveOffscreenRaid {
                sector: SectorId::AmberBelt,
                target_hub_id: 1,
                raider_power: 120.0,
                initial_raider_power: 120.0,
                remaining_raiders: 4,
                alert_cooldown: 10.0,
                low_hp_alerted: false,
            });
        // Step 125 ticks (> 2.0s raid step cadence)
        step_ticks(&mut app, 125);
        120.0
            - app
                .world()
                .resource::<SectorRaidState>()
                .offscreen_raids
                .first()
                .map_or(0.0, |r| r.raider_power)
    };

    let base_lost = step_offscreen_raid(0);
    let mast_lost = step_offscreen_raid(1);
    assert!(
        (mast_lost - base_lost * 1.15).abs() < 1e-2,
        "Off-screen raid power lost should scale by 1.15x with Mastery (base={base_lost}, mastery={mast_lost})"
    );
    assert!(
        calculate_defender_power(1, 0, 1, 1, true)
            > calculate_defender_power(1, 0, 1, 1, false) * 1.14
    );
}

#[test]
fn save_mastery_round_trip_rejects_older_version_and_reset_clears_mastery() {
    assert_eq!(SAVE_FORMAT_VERSION, 6);

    let mut app = build_headless_sim_app(0x5A1E_0004);
    {
        let mut ds = app.world_mut().resource_mut::<DefenseWaveState>();
        ds.highest_wave_cleared = 12;
        ds.defense_gate_clears = 3;
    }

    let snap = extract_save_data_from_world(app.world_mut()).unwrap();
    let encoded = encode_save(&snap, 1_750_000_000).unwrap();
    let validated = decode_and_validate_save(&encoded).unwrap();
    assert_eq!(validated.defense_gate_clears, 3);
    assert_eq!(validated.highest_defense_wave, 12);

    // Older v5 envelope must be rejected cleanly
    let old_raw = encoded.replacen(
        &format!("\"version\": {SAVE_FORMAT_VERSION}"),
        &format!("\"version\": {}", SAVE_FORMAT_VERSION - 1),
        1,
    );
    assert_ne!(old_raw, encoded);
    assert_eq!(
        decode_and_validate_save(&old_raw),
        Err(SaveValidationError::UnsupportedVersion {
            found: SAVE_FORMAT_VERSION - 1,
            expected: SAVE_FORMAT_VERSION,
        })
    );

    // Reset clears both defense_gate_clears (Mastery) and highest_wave_cleared
    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);
    {
        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(ds.defense_gate_clears, 0);
        assert_eq!(ds.highest_wave_cleared, 0);
        assert!(!ds.has_mastery());
    }

    // Loading validated v4 save restores Mastery cleanly
    app.world_mut()
        .write_message(LoadSaveDataMessage { data: validated });
    step_ticks(&mut app, 2);
    {
        let ds = app.world().resource::<DefenseWaveState>();
        assert_eq!(ds.defense_gate_clears, 3);
        assert_eq!(ds.highest_wave_cleared, 12);
        assert!(ds.has_mastery());
    }
}
