//! Headless multi-frame "Bot Play" integration tests for `crates/sim`.
//!
//! Runs a real Bevy 0.20.1 `App` (`MinimalPlugins` + `SimPlugin`, zero window/GPU)
//! with `SingleThreadedExecutor`, strict ambiguity detection, and `shuffle_seed`
//! schedule randomization enabled.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use domain::models::{AlienBehavior, AlienType, LaserAmmoType};
use sim::{
    Alien, AmmoStock, Health, LaserProjectile, LastHitTime, Player, PlayerInput, PlayerProgression,
    Position2D, SIM_FIXED_HZ, Shield, SimPlugin, WorldConfig,
};

fn build_headless_sim_app(shuffle_seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins(SimPlugin);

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
    let dt = Duration::from_secs_f64(1.0 / SIM_FIXED_HZ);
    for _ in 0..ticks {
        app.world_mut().resource_mut::<Time<()>>().advance_by(dt);
        app.update();
    }
}

fn player_position(app: &mut App) -> Vec2 {
    let mut q = app
        .world_mut()
        .query_filtered::<&Position2D, With<Player>>();
    q.single(app.world()).expect("player entity exists").0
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

    // Step across 120ms dash (8 ticks = 133ms) with move_axis zeroed after trigger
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

    // Pick the nearest non-Juggernaut alien so a 10-second dogfight reliably destroys it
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

    // Place player within approach distance of the target alien so the bot engages immediately
    let target_start = app.world().get::<Position2D>(target_entity).unwrap().0;
    let initial_target_hp = app.world().get::<Health>(target_entity).unwrap().current;
    let initial_target_shield = app.world().get::<Shield>(target_entity).unwrap().current;
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = target_start + Vec2::new(-550.0, 0.0);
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

            if dist > 320.0 {
                input.move_axis = Vec2::new(delta.x.signum(), delta.y.signum());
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
            if pq.iter(app.world()).any(|p| p.owner_is_player) {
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

    // Damage player and place inside Base Safe Zone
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

    // Place an alien just outside the Base Safe Zone (within detection range)
    let guard_alien = {
        let mut q = app
            .world_mut()
            .query::<(Entity, &mut Position2D, &mut Alien)>();
        let (entity, mut pos, mut alien) = q.iter_mut(app.world_mut()).next().unwrap();
        pos.0 = Vec2::new(safe_zone.x - 100.0, safe_center.y);
        alien.behavior = AlienBehavior::Chasing;
        entity
    };

    // Step past the 5.0s auto-repair delay (300 ticks) + 2.0s of active repair (120 ticks)
    step_fixed_ticks(&mut app, 420);

    // Verify alien retreated to Wandering and did not enter safe zone
    let alien_state = app.world().get::<Alien>(guard_alien).unwrap();
    let alien_pos = app.world().get::<Position2D>(guard_alien).unwrap().0;
    assert_eq!(alien_state.behavior, AlienBehavior::Wandering);
    assert!(
        !safe_zone.contains(domain::Position::new(alien_pos.x, alien_pos.y)),
        "Aliens must not chase into the Base Safe Zone"
    );

    // Verify player HP and shield regenerated
    let mut pq = app
        .world_mut()
        .query_filtered::<(&Health, &Shield), With<Player>>();
    let (hp, sh) = pq.single(app.world()).unwrap();
    assert!(
        hp.current > 5_000.0,
        "Expected player HP to regenerate above 5000, got {}",
        hp.current
    );
    assert!(
        sh.current > 2_000.0,
        "Expected player shield to regenerate above 2000, got {}",
        sh.current
    );
}
