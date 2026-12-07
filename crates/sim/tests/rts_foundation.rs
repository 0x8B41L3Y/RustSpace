//! Headless multi-faction & high-entity stress integration tests for the unified
//! `Faction` / `Combatant` pipeline and 2D uniform `SpatialIndex`.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::alien_hit_radius;
use domain::models::{AlienBehavior, AlienType, Faction, LaserAmmoType};
use sim::{
    Alien, AlienWander, Combatant, FireCooldown, Health, HomingRocket, LaserProjectile, Position2D,
    SIM_FIXED_HZ, Shield, SimPlugin, StatusEffects,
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

    // Prime Startup
    app.update();
    app
}

fn step_ticks(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        app.update();
    }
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

#[test]
fn test_allied_combatant_fights_and_is_targeted_by_enemies() {
    let mut app = build_headless_sim_app(0xFACC_0013);
    clear_all_aliens(&mut app);

    // Flagship Player remains safely parked in Base Safe Zone (spawn position ~3400, 3500).
    // Spawn a non-Player allied combatant (e.g., allied frigate/turret) in open space at (1200, 1200).
    let ally_pos = Vec2::new(1200.0, 1200.0);
    let ally = app
        .world_mut()
        .spawn((
            Combatant {
                faction: Faction::Player,
                hit_radius: 28.0,
                is_targetable: true,
            },
            Position2D(ally_pos),
            Transform::from_xyz(ally_pos.x, ally_pos.y, 6.0),
            Health {
                current: 8_000.0,
                max: 8_000.0,
            },
            Shield {
                current: 4_000.0,
                max: 4_000.0,
            },
        ))
        .id();

    // Spawn an Enemy Alien 260px to the right of the ally (well within detection & fire range)
    let alien_start = Vec2::new(1460.0, 1200.0);
    let alien = app
        .world_mut()
        .spawn((
            Alien {
                id: 7001,
                alien_type: AlienType::Swarmer,
                behavior: AlienBehavior::Wandering,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: alien_hit_radius(AlienType::Swarmer),
                is_targetable: true,
            },
            Position2D(alien_start),
            Transform::from_xyz(alien_start.x, alien_start.y, 5.0),
            Health {
                current: 10_000.0,
                max: 10_000.0,
            },
            Shield {
                current: 10_000.0,
                max: 10_000.0,
            },
            FireCooldown(0.05),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 10.0,
            },
        ))
        .id();

    // Advance 45 ticks (~0.75s): Alien must acquire, chase, and damage the allied combatant
    step_ticks(&mut app, 45);

    let alien_state = app.world().get::<Alien>(alien).unwrap();
    assert_eq!(
        alien_state.behavior,
        AlienBehavior::Chasing,
        "Enemy alien should acquire and chase the non-Player allied combatant"
    );

    let alien_pos_after = app.world().get::<Position2D>(alien).unwrap().0;
    assert!(
        alien_pos_after.distance(ally_pos) < alien_start.distance(ally_pos),
        "Enemy alien should move closer to the allied combatant"
    );

    let ally_hp = app.world().get::<Health>(ally).unwrap().current;
    let ally_shield = app.world().get::<Shield>(ally).unwrap().current;
    assert!(
        ally_hp < 8_000.0 || ally_shield < 4_000.0,
        "Enemy alien should fire at and damage the allied combatant (hp={ally_hp}, shield={ally_shield})"
    );

    // Now verify that a Faction::Player LaserProjectile and HomingRocket acquire and damage the Alien
    let alien_hp_before = app.world().get::<Health>(alien).unwrap().current;
    let alien_sh_before = app.world().get::<Shield>(alien).unwrap().current;
    let current_alien_pos = app.world().get::<Position2D>(alien).unwrap().0;

    let laser_origin = current_alien_pos - Vec2::new(60.0, 0.0);
    app.world_mut().spawn((
        LaserProjectile {
            faction: Faction::Player,
            owner_entity: Some(ally),
            ammo_type: LaserAmmoType::Plasma,
            angle: 0.0,
            speed: 900.0,
            traveled: 0.0,
            max_range: 400.0,
            damage: 1_200.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(laser_origin),
        Transform::from_xyz(laser_origin.x, laser_origin.y, 8.0),
    ));

    step_ticks(&mut app, 8);

    let hp_after_laser = app.world().get::<Health>(alien).unwrap().current;
    let sh_after_laser = app.world().get::<Shield>(alien).unwrap().current;
    let laser_dmg = (alien_hp_before - hp_after_laser) + (alien_sh_before - sh_after_laser);
    assert!(
        laser_dmg >= 1_190.0,
        "Faction::Player laser projectile should damage the enemy alien, got {laser_dmg}"
    );

    // Launch a Faction::Player HomingRocket slightly off-axis so it must steer via SpatialIndex
    let current_alien_pos = app.world().get::<Position2D>(alien).unwrap().0;
    let rocket_origin = current_alien_pos - Vec2::new(180.0, 40.0);
    app.world_mut().spawn((
        HomingRocket {
            faction: Faction::Player,
            angle: 0.0,
            speed: 700.0,
            turn_rate: 8.0,
            damage: 2_000.0,
            remaining_lifetime: 3.0,
            impact_radius: 24.0,
        },
        Position2D(rocket_origin),
        Transform::from_xyz(rocket_origin.x, rocket_origin.y, 9.0),
    ));

    step_ticks(&mut app, 35);

    let hp_after_rocket = app.world().get::<Health>(alien).unwrap().current;
    let sh_after_rocket = app.world().get::<Shield>(alien).unwrap().current;
    let rocket_dmg = (hp_after_laser - hp_after_rocket) + (sh_after_laser - sh_after_rocket);
    assert!(
        rocket_dmg >= 1_990.0,
        "Faction::Player HomingRocket should acquire and damage the enemy alien, got {rocket_dmg}"
    );
}

#[test]
fn test_spatial_grid_handles_250_combatants_and_150_projectiles_cleanly() {
    let mut app = build_headless_sim_app(0x2500_0150);
    clear_all_aliens(&mut app);

    // Spawn 250 mixed-faction combatants (125 Player-faction allies + 125 Enemy aliens)
    let mut allies = Vec::with_capacity(125);
    let mut enemies = Vec::with_capacity(125);

    for i in 0..125u32 {
        let row = (i / 13) as f32;
        let col = (i % 13) as f32;

        let ally_pos = Vec2::new(400.0 + col * 140.0, 400.0 + row * 140.0);
        let ally = app
            .world_mut()
            .spawn((
                Combatant {
                    faction: Faction::Player,
                    hit_radius: 24.0,
                    is_targetable: true,
                },
                Position2D(ally_pos),
                Transform::from_xyz(ally_pos.x, ally_pos.y, 6.0),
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
        allies.push(ally);

        let enemy_pos = Vec2::new(460.0 + col * 140.0, 400.0 + row * 140.0);
        let enemy = app
            .world_mut()
            .spawn((
                Alien {
                    id: 10_000 + u64::from(i),
                    alien_type: AlienType::Swarmer,
                    behavior: AlienBehavior::Wandering,
                    orbit_direction: if i % 2 == 0 { 1.0 } else { -1.0 },
                    heading: 0.0,
                },
                Combatant {
                    faction: Faction::Enemy,
                    hit_radius: alien_hit_radius(AlienType::Swarmer),
                    is_targetable: true,
                },
                Position2D(enemy_pos),
                Transform::from_xyz(enemy_pos.x, enemy_pos.y, 5.0),
                Health {
                    current: 3_000.0,
                    max: 3_000.0,
                },
                Shield {
                    current: 3_000.0,
                    max: 3_000.0,
                },
                FireCooldown(0.2 + (i % 10) as f32 * 0.1),
                StatusEffects::default(),
                AlienWander {
                    heading: 0.0,
                    retarget_timer: 3.0,
                },
            ))
            .id();
        enemies.push(enemy);
    }

    // Spawn 150 active projectiles across both factions aimed at nearby hostiles
    for i in 0..150u32 {
        let is_player_faction = i % 2 == 0;
        let idx = (i as usize) % 125;
        let row = (idx / 13) as f32;
        let col = (idx % 13) as f32;
        let (origin, angle, faction, owner) = if is_player_faction {
            (
                Vec2::new(410.0 + col * 140.0, 400.0 + row * 140.0),
                0.0,
                Faction::Player,
                Some(allies[idx]),
            )
        } else {
            (
                Vec2::new(450.0 + col * 140.0, 400.0 + row * 140.0),
                std::f32::consts::PI,
                Faction::Enemy,
                Some(enemies[idx]),
            )
        };

        app.world_mut().spawn((
            LaserProjectile {
                faction,
                owner_entity: owner,
                ammo_type: LaserAmmoType::Plasma,
                angle,
                speed: 850.0,
                traveled: 0.0,
                max_range: 350.0,
                damage: 800.0,
                is_mortar: false,
                splash_radius: 0.0,
            },
            Position2D(origin),
            Transform::from_xyz(origin.x, origin.y, 8.0),
        ));
    }

    // Advance 60 fixed 60 Hz ticks (1 full second of dense multi-faction combat)
    step_ticks(&mut app, 60);

    // Verify hits occurred across both factions and projectiles progressed/despawned cleanly
    let damaged_allies = allies
        .iter()
        .filter(|&&e| {
            app.world()
                .get::<Shield>(e)
                .is_some_and(|sh| sh.current < 2_000.0)
                || app
                    .world()
                    .get::<Health>(e)
                    .is_some_and(|hp| hp.current < 5_000.0)
        })
        .count();

    let damaged_or_destroyed_enemies = enemies
        .iter()
        .filter(|&&e| {
            app.world()
                .get::<Health>(e)
                .is_none_or(|hp| hp.current < 3_000.0)
                || app
                    .world()
                    .get::<Shield>(e)
                    .is_none_or(|sh| sh.current < 3_000.0)
        })
        .count();

    assert!(
        damaged_allies > 20,
        "Expected substantial enemy hits on allied fleet, got {damaged_allies}"
    );
    assert!(
        damaged_or_destroyed_enemies > 20,
        "Expected substantial allied hits on enemy fleet, got {damaged_or_destroyed_enemies}"
    );
}
