//! Headless integration tests for Multi-Sector Jump Gates, Enemy Distributions,
//! Deep-Sector Death Respawn, and Tractor-Beam Loot Collection.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::loot::{LootKind, LootReward};
use domain::models::{AlienType, LaserAmmoType};
use domain::sector::SectorId;
use sim::{
    ActiveSector, Alien, AmmoStock, Health, JumpGate, LootCollectedMessage, LootPickup, Player,
    PlayerInput, PlayerProgression, Position2D, SIM_FIXED_HZ, SectorChangedMessage, SimPlugin,
    WorldConfig, from_bevy_vec2,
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

fn find_gate_pos(app: &mut App, destination: SectorId) -> Vec2 {
    let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
    q.iter(app.world())
        .find(|(_, g)| g.destination == destination)
        .map(|(p, _)| p.0)
        .expect("expected jump gate to destination")
}

#[test]
fn test_jump_gate_transitions_sector_and_repopulates_world() {
    let mut app = build_headless_sim_app(0x7001_0001);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay
    );
    assert!(app.world().resource::<WorldConfig>().has_safe_zone);

    let gate_pos = find_gate_pos(&mut app, SectorId::AmberBelt);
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

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::AmberBelt
    );
    assert!(!app.world().resource::<WorldConfig>().has_safe_zone);

    let sector_msgs: Vec<SectorChangedMessage> = app
        .world()
        .resource::<Messages<SectorChangedMessage>>()
        .iter_current_update_messages()
        .copied()
        .collect();
    assert_eq!(sector_msgs.len(), 1);
    assert_eq!(sector_msgs[0].from, SectorId::FrontierBay);
    assert_eq!(sector_msgs[0].to, SectorId::AmberBelt);

    let gate_count = app
        .world_mut()
        .query::<&JumpGate>()
        .iter(app.world())
        .count();
    assert_eq!(gate_count, 2, "AmberBelt must have 2 Jump Gates");

    let alien_count = app.world_mut().query::<&Alien>().iter(app.world()).count();
    assert_eq!(alien_count, 22, "AmberBelt must populate 22 aliens");
}

#[test]
fn test_sector_enemy_distribution_and_death_respawn_to_frontier_bay() {
    let mut app = build_headless_sim_app(0x7001_0002);

    // FrontierBay must spawn zero Juggernauts
    let juggs_in_frontier = app
        .world_mut()
        .query::<&Alien>()
        .iter(app.world())
        .filter(|a| a.alien_type == AlienType::Juggernaut)
        .count();
    assert_eq!(juggs_in_frontier, 0, "FrontierBay must have 0 Juggernauts");

    // Warp FrontierBay -> AmberBelt
    let gate_to_amber = find_gate_pos(&mut app, SectorId::AmberBelt);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = gate_to_amber;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::AmberBelt
    );

    // Warp AmberBelt -> CrimsonRift
    let gate_to_crimson = find_gate_pos(&mut app, SectorId::CrimsonRift);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = gate_to_crimson;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::CrimsonRift
    );
    assert!(!app.world().resource::<WorldConfig>().has_safe_zone);

    // Destroy player in CrimsonRift
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Health, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().current = 0.0;
    }
    step_ticks(&mut app, 1);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::FrontierBay
    );
    let config = *app.world().resource::<WorldConfig>();
    assert!(config.has_safe_zone);

    let (player_pos, player_hp) = {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&Position2D, &Health), With<Player>>();
        let (p, h) = pq.single(app.world()).unwrap();
        (p.0, *h)
    };
    assert!(
        config.is_in_safe_zone(from_bevy_vec2(player_pos)),
        "respawned player must be inside FrontierBay Base Safe Zone"
    );
    assert!((player_hp.current - player_hp.max).abs() < 1e-3);
}

#[test]
fn test_tractor_beam_pulls_and_collects_bonus_box_and_cargo_drop() {
    let mut app = build_headless_sim_app(0x7001_0003);

    // Clear initial loot pickups and aliens so the test is isolated
    let to_despawn: Vec<Entity> = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, Or<(With<LootPickup>, With<Alien>)>>();
        q.iter(app.world()).collect()
    };
    for e in to_despawn {
        app.world_mut().despawn(e);
    }

    let player_pos = {
        let mut pq = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>();
        pq.single(app.world()).unwrap().0
    };

    // Place a BonusBox 105px to the right and a CargoDrop 95px to the left
    let box_reward = LootReward {
        credits: 1_200,
        scrap: 15,
        ammo: Some((LaserAmmoType::Cryo, 20)),
        rockets: 5,
    };
    let cargo_reward = LootReward {
        credits: 600,
        scrap: 10,
        ammo: Some((LaserAmmoType::Acid, 8)),
        rockets: 2,
    };

    let box_entity = app
        .world_mut()
        .spawn((
            LootPickup {
                kind: LootKind::BonusBox,
                reward: box_reward,
                lifetime_secs: f32::INFINITY,
                is_being_pulled: false,
            },
            Position2D(player_pos + Vec2::new(105.0, 0.0)),
            Transform::from_xyz(player_pos.x + 105.0, player_pos.y, 4.0),
        ))
        .id();

    let cargo_entity = app
        .world_mut()
        .spawn((
            LootPickup {
                kind: LootKind::CargoDrop,
                reward: cargo_reward,
                lifetime_secs: 45.0,
                is_being_pulled: false,
            },
            Position2D(player_pos + Vec2::new(-95.0, 0.0)),
            Transform::from_xyz(player_pos.x - 95.0, player_pos.y, 4.0),
        ))
        .id();

    let before_prog = *app.world().resource::<PlayerProgression>();
    let before_ammo = *app.world().resource::<AmmoStock>();

    // After 1 tick, both pickups should be actively pulled closer
    step_ticks(&mut app, 1);
    assert!(
        app.world()
            .get::<LootPickup>(box_entity)
            .expect("box still pulling")
            .is_being_pulled
    );
    assert!(
        app.world()
            .get::<LootPickup>(cargo_entity)
            .expect("cargo still pulling")
            .is_being_pulled
    );

    // Step enough ticks for 380 px/s tractor beam to pull both across ~105px into 32px collect radius
    let mut collected_msgs = Vec::new();
    for _ in 0..30 {
        app.update();
        collected_msgs.extend(
            app.world()
                .resource::<Messages<LootCollectedMessage>>()
                .iter_current_update_messages()
                .copied(),
        );
    }

    assert!(app.world().get_entity(box_entity).is_err());
    assert!(app.world().get_entity(cargo_entity).is_err());
    assert_eq!(collected_msgs.len(), 2);

    let after_prog = *app.world().resource::<PlayerProgression>();
    let after_ammo = *app.world().resource::<AmmoStock>();

    assert_eq!(after_prog.credits, before_prog.credits + 1_800);
    assert_eq!(after_prog.scrap, before_prog.scrap + 25);
    assert_eq!(after_ammo.cryo, before_ammo.cryo + 20);
    assert_eq!(after_ammo.acid, before_ammo.acid + 8);
    assert_eq!(after_ammo.rockets, before_ammo.rockets + 7);
}
