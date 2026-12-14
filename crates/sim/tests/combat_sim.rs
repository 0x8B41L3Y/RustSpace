//! Headless multi-frame "Bot Play" integration tests for `crates/sim`.
//!
//! Runs a real Bevy 0.20.1 `App` (`MinimalPlugins` + `SimPlugin`, zero window/GPU)
//! with `TimeUpdateStrategy::ManualDuration`, `SingleThreadedExecutor`, strict
//! ambiguity detection, and `shuffle_seed` schedule randomization enabled.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::alien_hit_radius;
use domain::models::{AlienBehavior, AlienType, Faction, LaserAmmoType, WeaponEmitterId};
use sim::{
    Alien, AlienWander, AmmoStock, Combatant, DashState, FireCooldown, Health, HomingRocket,
    LaserProjectile, LastHitTime, Player, PlayerDestroyedMessage, PlayerInput, PlayerProgression,
    Position2D, PurchaseWeaponEmitterMessage, SIM_FIXED_HZ, Shield, SimPlugin, SniperTelegraph,
    StatusEffects, WorldConfig,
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

    // Run Startup systems once
    app.update();
    app
}

fn step_fixed_ticks(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        app.update();
    }
}

fn player_position(app: &mut App) -> Vec2 {
    let mut q = app
        .world_mut()
        .query_filtered::<&Position2D, With<Player>>();
    q.single(app.world()).expect("player entity exists").0
}

fn clear_all_aliens(app: &mut App) {
    let entities: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in entities {
        app.world_mut().despawn(e);
    }
}

fn spawn_test_alien(
    app: &mut App,
    id: u64,
    alien_type: AlienType,
    pos: Vec2,
    hp: f32,
    shield: f32,
) -> Entity {
    app.world_mut()
        .spawn((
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
            FireCooldown(10.0),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 10.0,
            },
        ))
        .id()
}

#[test]
fn test_wasd_flight_and_micro_warp_dash() {
    let mut app = build_headless_sim_app(0x1111_2222);

    // Move player to open space
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(1000.0, 1000.0);
    }

    // Inject diagonal WASD input for 30 fixed ticks
    app.world_mut().resource_mut::<PlayerInput>().move_axis = Vec2::new(1.0, 1.0);
    step_fixed_ticks(&mut app, 30);

    let after_diag = player_position(&mut app);
    let moved_dist = after_diag.distance(Vec2::new(1000.0, 1000.0));
    let expected = 30.0 * 5.0; // 150px, NOT 150 * sqrt(2)
    assert!(
        (moved_dist - expected).abs() < 6.0,
        "Expected normalized diagonal travel ~{expected}px, got {moved_dist}px"
    );

    // Verify clean world boundary clamping
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(7995.0, 3995.0);
    }
    step_fixed_ticks(&mut app, 10);
    let clamped = player_position(&mut app);
    assert_eq!(clamped, Vec2::new(8000.0, 4000.0));

    // Verify Micro-Warp Dash (~300px over 120ms) and 3.0s cooldown rejection
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
    }
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.move_axis = Vec2::X;
        input.dash_pressed = true;
    }

    step_fixed_ticks(&mut app, 1);
    app.world_mut().resource_mut::<PlayerInput>().move_axis = Vec2::ZERO;
    step_fixed_ticks(&mut app, 8);

    let after_dash = player_position(&mut app);
    let dash_dist = after_dash.distance(Vec2::new(2000.0, 2000.0));
    assert!(
        (dash_dist - 300.0).abs() < 5.0,
        "Expected ~300px Micro-Warp Dash, got {dash_dist}px"
    );

    // Attempt a second dash immediately (well before 3.0s cooldown) -> must be rejected
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.move_axis = Vec2::ZERO;
        input.dash_pressed = true;
    }
    step_fixed_ticks(&mut app, 10);
    let after_rejected = player_position(&mut app);
    assert!(
        after_rejected.distance(after_dash) < 1.0,
        "Second dash before 3.0s cooldown should be rejected"
    );
}

#[test]
fn test_headless_bot_dogfight_kills_alien() {
    let mut app = build_headless_sim_app(0x3333_4444);
    let starting_ammo = app
        .world()
        .resource::<AmmoStock>()
        .quantity(LaserAmmoType::Plasma);

    let start_pos = player_position(&mut app);
    let target_entity = {
        let mut q = app.world_mut().query::<(Entity, &Alien, &Position2D)>();
        q.iter(app.world())
            .filter(|(_, alien, _)| alien.alien_type != AlienType::Juggernaut)
            .min_by(|(_, _, a), (_, _, b)| {
                a.0.distance_squared(start_pos)
                    .total_cmp(&b.0.distance_squared(start_pos))
            })
            .expect("at least one non-Juggernaut alien spawned")
            .0
    };

    let target_start = app.world().get::<Position2D>(target_entity).unwrap().0;
    let initial_target_hp = app.world().get::<Health>(target_entity).unwrap().current;
    let initial_target_shield = app.world().get::<Shield>(target_entity).unwrap().current;
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        let approach_x = if target_start.x > 600.0 {
            target_start.x - 420.0
        } else {
            target_start.x + 420.0
        };
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(approach_x, target_start.y);
    }

    let mut saw_projectile = false;
    let mut saw_target_damaged = false;
    let mut target_killed = false;

    for _ in 0..600 {
        let p_pos = player_position(&mut app);

        if let Some(a_pos) = app.world().get::<Position2D>(target_entity).map(|p| p.0) {
            let delta = a_pos - p_pos;
            let dist = delta.length();
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = a_pos;
            input.selected_ammo = LaserAmmoType::Plasma;

            if dist > 260.0 {
                let mx = if delta.x.abs() > 16.0 {
                    delta.x.signum()
                } else {
                    0.0
                };
                let my = if delta.y.abs() > 16.0 {
                    delta.y.signum()
                } else {
                    0.0
                };
                input.move_axis = Vec2::new(mx, my);
            } else {
                input.move_axis = Vec2::ZERO;
            }
            input.fire_primary = dist <= 460.0;
        } else {
            target_killed = true;
            break;
        }

        step_fixed_ticks(&mut app, 1);

        if !saw_projectile {
            let mut pq = app.world_mut().query::<&LaserProjectile>();
            if pq.iter(app.world()).any(|p| p.faction == Faction::Player) {
                saw_projectile = true;
            }
        }

        if let (Some(hp), Some(sh)) = (
            app.world().get::<Health>(target_entity),
            app.world().get::<Shield>(target_entity),
        ) {
            if hp.current < initial_target_hp || sh.current < initial_target_shield {
                saw_target_damaged = true;
            }
        } else {
            target_killed = true;
            break;
        }
    }

    assert!(
        saw_projectile,
        "Player should have spawned laser projectiles"
    );
    assert!(saw_target_damaged, "Target alien should have taken damage");
    assert!(
        target_killed,
        "Target alien should have been destroyed within 600 ticks"
    );

    let prog = *app.world().resource::<PlayerProgression>();
    assert!(prog.aliens_defeated >= 1);
    assert!(prog.xp > 0);
    assert!(prog.credits > 0);
    assert!(prog.scrap > 0);

    let remaining_ammo = app
        .world()
        .resource::<AmmoStock>()
        .quantity(LaserAmmoType::Plasma);
    assert!(
        remaining_ammo < starting_ammo,
        "Plasma ammo should have been consumed"
    );
}

#[test]
fn test_safe_zone_retreat_and_auto_repair() {
    let mut app = build_headless_sim_app(0x5555_6666);
    let safe_zone = app.world().resource::<WorldConfig>().safe_zone_rect();
    let safe_center = Vec2::new(safe_zone.center().x, safe_zone.center().y);

    let now_secs = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
    {
        let mut q = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut Health, &mut Shield, &mut LastHitTime), With<Player>>();
        let (mut pos, mut hp, mut sh, mut last_hit) = q.single_mut(app.world_mut()).unwrap();
        pos.0 = safe_center;
        hp.current = 5_000.0;
        sh.current = 2_000.0;
        last_hit.0 = now_secs;
    }

    let guard_alien = {
        let mut q = app
            .world_mut()
            .query::<(Entity, &mut Position2D, &mut Alien)>();
        let (entity, mut pos, mut alien) = q.iter_mut(app.world_mut()).next().unwrap();
        pos.0 = Vec2::new(safe_zone.x - 100.0, safe_center.y);
        alien.behavior = AlienBehavior::Chasing;
        entity
    };

    step_fixed_ticks(&mut app, 420);

    let alien_state = app.world().get::<Alien>(guard_alien).unwrap();
    let alien_pos = app.world().get::<Position2D>(guard_alien).unwrap().0;
    assert_eq!(alien_state.behavior, AlienBehavior::Wandering);
    assert!(
        !safe_zone.contains(domain::Position::new(alien_pos.x, alien_pos.y)),
        "Aliens must not chase into the Base Safe Zone"
    );

    let mut pq = app
        .world_mut()
        .query_filtered::<(&Health, &Shield), With<Player>>();
    let (hp, sh) = pq.single(app.world()).unwrap();
    assert!(hp.current > 5_000.0);
    assert!(sh.current > 2_000.0);
}

#[test]
fn test_homing_rockets_and_emp_shockwave() {
    let mut app = build_headless_sim_app(0x7777_8888);
    clear_all_aliens(&mut app);

    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
    }
    let alien = spawn_test_alien(
        &mut app,
        101,
        AlienType::Juggernaut,
        Vec2::new(2300.0, 2060.0),
        25_000.0,
        20_000.0,
    );

    // 1. Trigger EMP within 450px -> alien shield drops by 35% (20,000 -> 13,000)
    app.world_mut().resource_mut::<PlayerInput>().emp_pressed = true;
    step_fixed_ticks(&mut app, 1);

    let shield_after_emp = app.world().get::<Shield>(alien).unwrap().current;
    assert!(
        (shield_after_emp - 13_000.0).abs() < 1.0,
        "Expected EMP to strip 35% shield (13000), got {shield_after_emp}"
    );

    // 2. Launch homing rocket salvo -> consumes 3 rockets, spawns 3 HomingRockets, curves & deals damage
    let rockets_before = app.world().resource::<AmmoStock>().rockets;
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = Vec2::new(2300.0, 2060.0);
        input.launch_rockets_pressed = true;
    }
    step_fixed_ticks(&mut app, 1);

    let rockets_after = app.world().resource::<AmmoStock>().rockets;
    assert_eq!(rockets_before - rockets_after, 3);

    let active_rockets = {
        let mut rq = app.world_mut().query::<&HomingRocket>();
        rq.iter(app.world()).count()
    };
    assert_eq!(active_rockets, 3);

    // Step 60 ticks (1.0s) so rockets curve into the alien and detonate
    step_fixed_ticks(&mut app, 60);
    let hp_after = app.world().get::<Health>(alien).unwrap().current;
    let shield_after = app.world().get::<Shield>(alien).unwrap().current;
    assert!(
        hp_after < 25_000.0 || shield_after < shield_after_emp,
        "Homing rockets should have curved and damaged the alien"
    );
}

#[test]
fn test_elemental_ammo_status_effects_and_chain_lightning() {
    // --- A. X2 Cryo slows alien movement speed by ~45% ---
    {
        let mut app = build_headless_sim_app(0x9999_0001);
        clear_all_aliens(&mut app);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Position2D, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(1000.0, 1000.0);
        }
        let target = spawn_test_alien(
            &mut app,
            201,
            AlienType::Swarmer,
            Vec2::new(1350.0, 1000.0),
            10_000.0,
            10_000.0,
        );

        // Measure unchilled chase speed over 10 ticks
        let pos_before_normal = app.world().get::<Position2D>(target).unwrap().0;
        step_fixed_ticks(&mut app, 10);
        let normal_step =
            pos_before_normal.distance(app.world().get::<Position2D>(target).unwrap().0);

        // Fire X2 Cryo shot at target and wait for impact
        {
            let a_pos = app.world().get::<Position2D>(target).unwrap().0;
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = a_pos;
            input.selected_ammo = LaserAmmoType::Cryo;
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
        step_fixed_ticks(&mut app, 25);

        let pos_before_chill = app.world().get::<Position2D>(target).unwrap().0;
        step_fixed_ticks(&mut app, 10);
        let chilled_step =
            pos_before_chill.distance(app.world().get::<Position2D>(target).unwrap().0);

        let ratio = chilled_step / normal_step;
        assert!(
            (ratio - 0.55).abs() < 0.08,
            "Expected Cryo Chill to reduce speed to ~55% (45% slow), got {:.2}%",
            ratio * 100.0
        );
    }

    // --- B. X3 Acid applies Corrode DoT tick after 1.0s ---
    {
        let mut app = build_headless_sim_app(0x9999_0002);
        clear_all_aliens(&mut app);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Position2D, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(1000.0, 1000.0);
        }
        let target = spawn_test_alien(
            &mut app,
            202,
            AlienType::Juggernaut,
            Vec2::new(1120.0, 1000.0),
            25_000.0,
            20_000.0,
        );

        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(1120.0, 1000.0);
            input.selected_ammo = LaserAmmoType::Acid;
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
        step_fixed_ticks(&mut app, 15); // let bolt impact

        let hp_after_hit = app.world().get::<Health>(target).unwrap().current;
        let sh_after_hit = app.world().get::<Shield>(target).unwrap().current;

        // Step 90 ticks (1.5s) -> corrosion tick reduces shield/HP
        step_fixed_ticks(&mut app, 90);
        let hp_after_dot = app.world().get::<Health>(target).unwrap().current;
        let sh_after_dot = app.world().get::<Shield>(target).unwrap().current;
        assert!(
            hp_after_dot < hp_after_hit && sh_after_dot < sh_after_hit,
            "Acid Corrode DoT should reduce both shield and HP after 1.5s"
        );
    }

    // --- C. X4 Arc chains 50% damage to 2 nearby aliens ---
    {
        let mut app = build_headless_sim_app(0x9999_0003);
        clear_all_aliens(&mut app);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Position2D, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(1000.0, 1000.0);
        }
        let primary = spawn_test_alien(
            &mut app,
            301,
            AlienType::Juggernaut,
            Vec2::new(1140.0, 1000.0),
            25_000.0,
            20_000.0,
        );
        let neighbor1 = spawn_test_alien(
            &mut app,
            302,
            AlienType::Juggernaut,
            Vec2::new(1240.0, 1050.0),
            25_000.0,
            20_000.0,
        );
        let neighbor2 = spawn_test_alien(
            &mut app,
            303,
            AlienType::Juggernaut,
            Vec2::new(1340.0, 1050.0),
            25_000.0,
            20_000.0,
        );

        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(1140.0, 1000.0);
            input.selected_ammo = LaserAmmoType::Arc;
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
        step_fixed_ticks(&mut app, 15);

        // Primary took 4000 dmg (2400 shield, 1600 hp); each neighbor took 2000 dmg (1200 shield, 800 hp)
        assert!(app.world().get::<Health>(primary).unwrap().current < 24_000.0);
        let n1_lost = 25_000.0 - app.world().get::<Health>(neighbor1).unwrap().current
            + (20_000.0 - app.world().get::<Shield>(neighbor1).unwrap().current);
        let n2_lost = 25_000.0 - app.world().get::<Health>(neighbor2).unwrap().current
            + (20_000.0 - app.world().get::<Shield>(neighbor2).unwrap().current);
        assert!(
            (n1_lost - 2_000.0).abs() < 1.0 && (n2_lost - 2_000.0).abs() < 1.0,
            "Expected both neighbors to take 2000 chained damage (50%), got {n1_lost} and {n2_lost}"
        );
    }

    // --- D. X5 SAB drains alien shield and restores player shield (no hull damage) ---
    {
        let mut app = build_headless_sim_app(0x9999_0004);
        clear_all_aliens(&mut app);
        let now_secs = app.world().resource::<Time<Fixed>>().elapsed_secs_f64();
        {
            let mut q = app
                .world_mut()
                .query_filtered::<(&mut Position2D, &mut Shield, &mut LastHitTime), With<Player>>();
            let (mut pos, mut sh, mut last_hit) = q.single_mut(app.world_mut()).unwrap();
            pos.0 = Vec2::new(1000.0, 1000.0);
            sh.current = 1_000.0;
            // Suppress auto-repair during this 15-tick SAB assertion
            last_hit.0 = now_secs;
        }
        let target = spawn_test_alien(
            &mut app,
            401,
            AlienType::Juggernaut,
            Vec2::new(1140.0, 1000.0),
            25_000.0,
            10_000.0,
        );

        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(1140.0, 1000.0);
            input.selected_ammo = LaserAmmoType::Sab;
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
        step_fixed_ticks(&mut app, 15);

        assert_eq!(app.world().get::<Health>(target).unwrap().current, 25_000.0);
        assert_eq!(app.world().get::<Shield>(target).unwrap().current, 8_000.0);
        let mut pq = app.world_mut().query_filtered::<&Shield, With<Player>>();
        assert_eq!(pq.single(app.world()).unwrap().current, 3_000.0);
    }
}

#[test]
fn test_weapon_emitters_flak_railgun_mortar() {
    // --- 1. Flak spawns 5 projectiles ---
    {
        let mut app = build_headless_sim_app(0xAAAA_0001);
        clear_all_aliens(&mut app);
        app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
        app.world_mut().write_message(PurchaseWeaponEmitterMessage {
            emitter: WeaponEmitterId::Flak,
        });
        step_fixed_ticks(&mut app, 1);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Position2D, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
        }
        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(2500.0, 2000.0);
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);
        let bolts = {
            let mut pq = app.world_mut().query::<&LaserProjectile>();
            pq.iter(app.world())
                .filter(|p| p.faction == Faction::Player)
                .count()
        };
        assert_eq!(bolts, 5, "Flak must spawn 5 bolts per shot");
    }

    // --- 2. Railgun pierces two lined-up aliens and applies 12px backward recoil ---
    {
        let mut app = build_headless_sim_app(0xAAAA_0002);
        clear_all_aliens(&mut app);
        app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
        app.world_mut().write_message(PurchaseWeaponEmitterMessage {
            emitter: WeaponEmitterId::Railgun,
        });
        step_fixed_ticks(&mut app, 1);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Position2D, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
        }
        let a1 = spawn_test_alien(
            &mut app,
            501,
            AlienType::Juggernaut,
            Vec2::new(2200.0, 2000.0),
            25_000.0,
            20_000.0,
        );
        let a2 = spawn_test_alien(
            &mut app,
            502,
            AlienType::Juggernaut,
            Vec2::new(2400.0, 2000.0),
            25_000.0,
            20_000.0,
        );

        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(2500.0, 2000.0);
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);

        assert!(app.world().get::<Health>(a1).unwrap().current < 25_000.0);
        assert!(app.world().get::<Health>(a2).unwrap().current < 25_000.0);

        let after_recoil = player_position(&mut app);
        assert!(
            (after_recoil.x - 1988.0).abs() < 1.0,
            "Expected 12px backward recoil to x=1988, got {}",
            after_recoil.x
        );
    }

    // --- 3. Mortar deals 100% direct + 50% AoE splash damage to nearby second alien ---
    {
        let mut app = build_headless_sim_app(0xAAAA_0003);
        clear_all_aliens(&mut app);
        app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
        app.world_mut().write_message(PurchaseWeaponEmitterMessage {
            emitter: WeaponEmitterId::Mortar,
        });
        step_fixed_ticks(&mut app, 1);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut Position2D, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
        }
        let direct = spawn_test_alien(
            &mut app,
            601,
            AlienType::Juggernaut,
            Vec2::new(2160.0, 2000.0),
            25_000.0,
            20_000.0,
        );
        let splash = spawn_test_alien(
            &mut app,
            602,
            AlienType::Juggernaut,
            Vec2::new(2160.0, 2080.0), // 80px away, within 120px splash radius
            25_000.0,
            20_000.0,
        );

        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(2160.0, 2000.0);
            input.fire_primary = true;
        }
        step_fixed_ticks(&mut app, 1);
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
        step_fixed_ticks(&mut app, 25);

        let direct_lost = (25_000.0 - app.world().get::<Health>(direct).unwrap().current)
            + (20_000.0 - app.world().get::<Shield>(direct).unwrap().current);
        let splash_lost = (25_000.0 - app.world().get::<Health>(splash).unwrap().current)
            + (20_000.0 - app.world().get::<Shield>(splash).unwrap().current);

        assert!(
            (direct_lost - 1_000.0).abs() < 1.0,
            "Expected 1000 direct mortar damage, got {direct_lost}"
        );
        assert!(
            (splash_lost - 500.0).abs() < 1.0,
            "Expected 500 splash mortar damage (50%), got {splash_lost}"
        );
    }
}

#[test]
fn test_player_death_emits_message_and_respawns_at_base() {
    let mut app = build_headless_sim_app(0xBBBB_0001);
    clear_all_aliens(&mut app);

    let safe_zone = app.world().resource::<WorldConfig>().safe_zone_rect();
    let expected_center = Vec2::new(safe_zone.center().x, safe_zone.center().y);
    let death_pos = Vec2::new(1500.0, 1500.0);

    // Place player outside the safe zone with 0 HP, depleted shield, and active dash state
    {
        let mut q = app.world_mut().query_filtered::<(
            &mut Position2D,
            &mut Health,
            &mut Shield,
            &mut DashState,
            &mut LastHitTime,
        ), With<Player>>();
        let (mut pos, mut hp, mut sh, mut dash, mut last_hit) =
            q.single_mut(app.world_mut()).unwrap();
        pos.0 = death_pos;
        hp.current = 0.0;
        sh.current = 0.0;
        dash.last_dash_time = 5.0;
        dash.active_timer = 0.1;
        dash.start = death_pos;
        dash.end = death_pos;
        last_hit.0 = 5.0;
    }

    // Spawn a Sniper with an active SniperTelegraph locking onto the player
    let sniper = spawn_test_alien(
        &mut app,
        701,
        AlienType::Sniper,
        Vec2::new(1800.0, 1500.0),
        5_000.0,
        3_000.0,
    );
    app.world_mut().entity_mut(sniper).insert(SniperTelegraph {
        target_pos: death_pos,
        locked_angle: 0.0,
        timer: 0.25,
        locked: false,
    });

    // Step 1 fixed tick: player_death_and_respawn_system should trigger
    step_fixed_ticks(&mut app, 1);

    // 1. PlayerDestroyedMessage emitted with death position
    let destroyed_msgs = app.world().resource::<Messages<PlayerDestroyedMessage>>();
    let mut cursor = destroyed_msgs.get_cursor();
    let events: Vec<PlayerDestroyedMessage> = cursor.read(destroyed_msgs).copied().collect();
    assert_eq!(
        events.len(),
        1,
        "Expected exactly 1 PlayerDestroyedMessage on player death"
    );
    assert!(
        events[0].position.distance(death_pos) < 1.0,
        "Expected PlayerDestroyedMessage at death position {death_pos}, got {}",
        events[0].position
    );

    // 2. Player respawned at Base Safe Zone center with full HP/Shield and reset DashState/LastHitTime
    {
        let mut q = app.world_mut().query_filtered::<(
            &Position2D,
            &Health,
            &Shield,
            &DashState,
            &LastHitTime,
        ), With<Player>>();
        let (pos, hp, sh, dash, last_hit) = q.single(app.world()).unwrap();
        assert!(
            safe_zone.contains(domain::Position::new(pos.0.x, pos.0.y)),
            "Player should respawn inside Base Safe Zone, got {}",
            pos.0
        );
        assert!(
            pos.0.distance(expected_center) < 1.0,
            "Player should respawn at Base Safe Zone center {expected_center}, got {}",
            pos.0
        );
        assert_eq!(hp.current, hp.max, "Player HP should be fully restored");
        assert_eq!(sh.current, sh.max, "Player Shield should be fully restored");
        assert!(!dash.is_dashing(), "DashState should be reset");
        assert!(last_hit.0 < 0.0, "LastHitTime should be reset");
    }

    // 3. SniperTelegraph cleared on the sniper targeting the dead player
    assert!(
        app.world().get::<SniperTelegraph>(sniper).is_none(),
        "SniperTelegraph should be cleared on player death"
    );
}
