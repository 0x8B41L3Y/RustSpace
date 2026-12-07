//! Headless integration tests for new tactical NPC roles (`AegisWeaver`, `HiveCarrier`,
//! `Mite`, `Sapper`, `ProximityMine`) and neutral `AmbientShip`s in Frontier Bay.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::{alien_hit_radius, alien_stats};
use domain::models::{AlienBehavior, AlienType, Faction};
use domain::sector::SectorId;
use sim::{
    Alien, AlienWander, AmbientShip, AmbientShipKind, CarrierSpawner, Combatant, FireCooldown,
    Health, JumpGate, MineDetonatedMessage, MineLayerCooldown, PendingAlienRespawns, Player,
    PlayerInput, Position2D, ProximityMine, SIM_FIXED_HZ, Shield, ShieldTether, SimPlugin,
    StatusEffects,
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

fn spawn_custom_alien(app: &mut App, id: u64, alien_type: AlienType, pos: Vec2) -> Entity {
    let stats = alien_stats(alien_type);
    let mut e = app.world_mut().spawn((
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
            current: stats.hp,
            max: stats.hp,
        },
        Shield {
            current: stats.shield,
            max: stats.shield,
        },
        FireCooldown(10.0),
        StatusEffects::default(),
        AlienWander {
            heading: 0.0,
            retarget_timer: 10.0,
        },
    ));
    match alien_type {
        AlienType::HiveCarrier => {
            e.insert(CarrierSpawner {
                cooldown: 0.2,
                active_mites: 0,
            });
        }
        AlienType::Sapper => {
            e.insert(MineLayerCooldown(0.1));
        }
        _ => {}
    }
    e.id()
}

#[test]
fn test_aegis_weaver_regenerates_ally_shield() {
    let mut app = build_headless_sim_app(0x8001_0001);
    clear_all_aliens(&mut app);

    let jugg = spawn_custom_alien(
        &mut app,
        9001,
        AlienType::Juggernaut,
        Vec2::new(2000.0, 2000.0),
    );
    let weaver = spawn_custom_alien(
        &mut app,
        9002,
        AlienType::AegisWeaver,
        Vec2::new(2200.0, 2000.0),
    );

    // Damage the Juggernaut's shield
    app.world_mut().get_mut::<Shield>(jugg).unwrap().current = 10_000.0;

    step_ticks(&mut app, 60);

    let jugg_shield = app.world().get::<Shield>(jugg).unwrap().current;
    assert!(
        jugg_shield > 10_350.0,
        "AegisWeaver should regenerate Juggernaut shield (~450/sec), got {jugg_shield}"
    );
    let tether = app.world().get::<ShieldTether>(weaver);
    assert!(
        tether.is_some(),
        "AegisWeaver should maintain active ShieldTether"
    );
    assert_eq!(tether.unwrap().target_entity, jugg);
}

#[test]
fn test_hive_carrier_deploys_mites_up_to_cap() {
    let mut app = build_headless_sim_app(0x8001_0002);
    clear_all_aliens(&mut app);

    // Move player into open space near the HiveCarrier
    let player_pos = Vec2::new(2000.0, 2000.0);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = player_pos;
    }

    let carrier = spawn_custom_alien(
        &mut app,
        9101,
        AlienType::HiveCarrier,
        Vec2::new(2350.0, 2000.0),
    );

    // Run enough ticks for 4+ waves (6.5s * 4 = 26s -> 1560 ticks)
    // Keep player HP topped up so player doesn't die and reset sector
    for _ in 0..25 {
        step_ticks(&mut app, 60);
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Health, With<Player>>();
        let mut hp = pq.single_mut(app.world_mut()).unwrap();
        hp.current = hp.max;
    }

    let mites: Vec<Entity> = {
        let mut q = app.world_mut().query::<(Entity, &Alien)>();
        q.iter(app.world())
            .filter(|(_, a)| a.alien_type == AlienType::Mite)
            .map(|(e, _)| e)
            .collect()
    };
    assert_eq!(mites.len(), 6, "HiveCarrier must cap active Mites at 6");
    assert_eq!(
        app.world()
            .get::<CarrierSpawner>(carrier)
            .unwrap()
            .active_mites,
        6
    );

    // Destroying a Mite must decrement active_mites and NOT push to PendingAlienRespawns
    let respawns_before = app.world().resource::<PendingAlienRespawns>().timers.len();
    app.world_mut().get_mut::<Health>(mites[0]).unwrap().current = 0.0;
    step_ticks(&mut app, 1);

    let respawns_after = app.world().resource::<PendingAlienRespawns>().timers.len();
    assert_eq!(
        respawns_before, respawns_after,
        "destroying a Mite must not queue a sector alien respawn"
    );
    assert_eq!(
        app.world()
            .get::<CarrierSpawner>(carrier)
            .unwrap()
            .active_mites,
        5
    );
}

#[test]
fn test_sapper_drops_proximity_mine_that_arms_and_detonates() {
    let mut app = build_headless_sim_app(0x8001_0003);
    clear_all_aliens(&mut app);

    let player_pos = Vec2::new(2000.0, 2000.0);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = player_pos;
    }

    let _sapper = spawn_custom_alien(&mut app, 9201, AlienType::Sapper, Vec2::new(2300.0, 2000.0));

    // Step 15 ticks so Sapper drops a mine (initial cooldown 0.1s)
    step_ticks(&mut app, 15);
    let mine_pos = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<ProximityMine>>();
        q.iter(app.world())
            .next()
            .expect("Sapper should deploy a ProximityMine")
            .0
    };

    // Wait > 1.0s for mine to arm
    step_ticks(&mut app, 70);

    let (hp_before, sh_before) = {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&Health, &Shield), With<Player>>();
        let (h, s) = pq.single(app.world()).unwrap();
        (h.current, s.current)
    };

    // Move player into mine trigger radius
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = mine_pos + Vec2::new(20.0, 0.0);
    }

    step_ticks(&mut app, 1);

    let det_msgs: Vec<MineDetonatedMessage> = app
        .world()
        .resource::<Messages<MineDetonatedMessage>>()
        .iter_current_update_messages()
        .copied()
        .collect();
    assert!(
        !det_msgs.is_empty(),
        "armed ProximityMine should emit MineDetonatedMessage on player contact"
    );

    let (hp_after, sh_after) = {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&Health, &Shield), With<Player>>();
        let (h, s) = pq.single(app.world()).unwrap();
        (h.current, s.current)
    };
    assert!(
        hp_after < hp_before || sh_after < sh_before,
        "detonating mine should damage player"
    );
}

#[test]
fn test_ambient_ships_spawn_in_frontier_bay_and_despawn_on_warp() {
    let mut app = build_headless_sim_app(0x8001_0004);

    let initial_ships: Vec<(AmbientShipKind, Vec2)> = {
        let mut q = app.world_mut().query::<(&AmbientShip, &Position2D)>();
        q.iter(app.world()).map(|(s, p)| (s.kind, p.0)).collect()
    };
    let freighters = initial_ships
        .iter()
        .filter(|(k, _)| *k == AmbientShipKind::CargoFreighter)
        .count();
    let patrols = initial_ships
        .iter()
        .filter(|(k, _)| *k == AmbientShipKind::BasePatrolDrone)
        .count();
    assert_eq!(freighters, 2, "FrontierBay should have 2 CargoFreighters");
    assert_eq!(patrols, 2, "FrontierBay should have 2 BasePatrolDrones");

    // Step 30 ticks and confirm ambient ships move
    step_ticks(&mut app, 30);
    let moved_ships: Vec<Vec2> = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<AmbientShip>>();
        q.iter(app.world()).map(|p| p.0).collect()
    };
    assert!(
        initial_ships
            .iter()
            .zip(moved_ships.iter())
            .all(|((_, p0), p1)| p0.distance(*p1) > 1.0),
        "all ambient ships should move smoothly over time"
    );

    // Warp to AmberBelt and confirm ambient ships are despawned
    let gate_pos = {
        let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
        q.iter(app.world())
            .find(|(_, g)| g.destination == SectorId::AmberBelt)
            .map(|(p, _)| p.0)
            .unwrap()
    };
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = gate_pos;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(&mut app, 1);

    let remaining = app
        .world_mut()
        .query::<&AmbientShip>()
        .iter(app.world())
        .count();
    assert_eq!(
        remaining, 0,
        "AmbientShips must despawn when leaving FrontierBay"
    );
}
