//! Headless integration tests for Personal Fleet recruitment, command capacity,
//! boid-flocking combat, Aegis shield-tether healing, and Jump Gate escort.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::alien_hit_radius;
use domain::fleet::FleetUnitKind;
use domain::models::{AlienBehavior, AlienType, Faction};
use domain::sector::SectorId;
use sim::{
    ActiveSector, Alien, AlienWander, AlliedShieldTether, Combatant, FireCooldown,
    FleetOrderCommand, FleetOrderIssuedMessage, FleetUnit, Health, IssueFleetOrderMessage,
    JumpGate, LaserProjectile, Player, PlayerInput, PlayerProgression, Position2D,
    RecruitFleetUnitMessage, SIM_FIXED_HZ, Shield, SimPlugin, StatusEffects,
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

#[test]
fn test_recruit_fleet_respects_command_capacity_and_fought_alien() {
    let mut app = build_headless_sim_app(0xF1EE_0001);
    clear_all_aliens(&mut app);

    // Move player into open space so combat occurs cleanly outside Base Safe Zone
    let flagship_pos = Vec2::new(1_200.0, 1_200.0);
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = flagship_pos;
    }

    // Grant resources
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
    }

    // DartMk1 has Command Capacity = 4.
    // Recruit 1 Vanguard (1 CMD) + 1 Siege Frigate (3 CMD) = 4 CMD (full).
    // Attempt 1 extra Vanguard (would be 5 CMD) -> must be rejected!
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::SiegeFrigate,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    let units: Vec<FleetUnitKind> = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.iter(app.world()).map(|u| u.kind).collect()
    };
    assert_eq!(
        units.len(),
        2,
        "Over-capacity 3rd unit should be rejected on DartMk1 (4 CMD cap)"
    );
    assert!(units.contains(&FleetUnitKind::VanguardInterceptor));
    assert!(units.contains(&FleetUnitKind::SiegeFrigate));

    // Place a Swarmer enemy within weapon range (220px to the right of flagship)
    let alien_pos = flagship_pos + Vec2::new(220.0, 0.0);
    let alien = app
        .world_mut()
        .spawn((
            Alien {
                id: 9001,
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
            Position2D(alien_pos),
            Transform::from_xyz(alien_pos.x, alien_pos.y, 5.0),
            Health {
                current: 2_500.0,
                max: 2_500.0,
            },
            Shield {
                current: 1_500.0,
                max: 1_500.0,
            },
            FireCooldown(10.0),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 10.0,
            },
        ))
        .id();

    let mut saw_player_faction_projectile = false;
    let mut alien_destroyed = false;
    for _ in 0..180 {
        app.update();
        if !saw_player_faction_projectile {
            let mut pq = app.world_mut().query::<&LaserProjectile>();
            if pq.iter(app.world()).any(|p| p.faction == Faction::Player) {
                saw_player_faction_projectile = true;
            }
        }
        if app.world().get_entity(alien).is_err() {
            alien_destroyed = true;
            break;
        }
    }

    assert!(
        saw_player_faction_projectile,
        "Fleet units must fire Faction::Player projectiles at nearby hostile"
    );
    assert!(
        alien_destroyed,
        "Fleet units must destroy the nearby hostile alien"
    );
}

#[test]
fn test_aegis_drone_heals_damaged_flagship_shield() {
    let mut app = build_headless_sim_app(0xF1EE_0002);
    clear_all_aliens(&mut app);

    // Grant resources and damage flagship shield
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
    }
    let initial_shield = {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Shield, With<Player>>();
        let mut sh = q.single_mut(app.world_mut()).unwrap();
        sh.current = sh.max * 0.25;
        sh.current
    };

    // Recruit Aegis Support Drone (2 CMD)
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::AegisSupportDrone,
    });
    step_ticks(&mut app, 60);

    let shield_after = {
        let mut q = app.world_mut().query_filtered::<&Shield, With<Player>>();
        q.single(app.world()).unwrap().current
    };
    assert!(
        shield_after > initial_shield + 300.0,
        "AegisSupportDrone must heal damaged flagship shield (before={initial_shield}, after={shield_after})"
    );

    let active_tethers = {
        let mut q = app
            .world_mut()
            .query_filtered::<&AlliedShieldTether, With<FleetUnit>>();
        q.iter(app.world()).count()
    };
    assert_eq!(
        active_tethers, 1,
        "AegisSupportDrone should maintain an active AlliedShieldTether while healing"
    );
}

#[test]
fn test_fleet_units_follow_flagship_through_jump_gate() {
    let mut app = build_headless_sim_app(0xF1EE_0003);

    // Grant resources and recruit 2 Vanguards in FrontierBay
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
    }
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    // Locate FrontierBay -> AmberBelt Jump Gate and activate it
    let (gate_pos, arrival_pos) = {
        let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
        let (pos, gate) = q
            .iter(app.world())
            .find(|(_, g)| g.destination == SectorId::AmberBelt)
            .expect("FrontierBay must have Jump Gate to AmberBelt");
        (pos.0, gate.arrival_pos)
    };
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = gate_pos;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(&mut app, 2);

    assert_eq!(
        app.world().resource::<ActiveSector>().current,
        SectorId::AmberBelt
    );

    let fleet_positions: Vec<Vec2> = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<FleetUnit>>();
        q.iter(app.world()).map(|p| p.0).collect()
    };
    assert_eq!(
        fleet_positions.len(),
        2,
        "Both recruited FleetUnits must survive Jump Gate warp"
    );
    for pos in fleet_positions {
        let dist = pos.distance(arrival_pos);
        assert!(
            dist < 220.0,
            "Warped FleetUnit should reposition near AmberBelt arrival point (dist={dist})"
        );
    }
}

#[test]
fn test_issue_move_order_spreads_units_in_formation() {
    let mut app = build_headless_sim_app(0xF1EE_0010);
    clear_all_aliens(&mut app);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
    }

    // Recruit 4 Vanguards (4 CMD = DartMk1 capacity)
    for _ in 0..4 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let unit_ids: Vec<u64> = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.iter(app.world()).map(|u| u.id).collect()
    };
    assert_eq!(unit_ids.len(), 4);

    let flagship_pos = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>();
        q.single(app.world()).unwrap().0
    };
    let target_dest = flagship_pos + Vec2::new(-420.0, 140.0);
    app.world_mut().write_message(IssueFleetOrderMessage {
        unit_ids,
        order_kind: FleetOrderCommand::MoveTo(target_dest),
    });

    // Advance enough ticks for all 4 Vanguards to fly to target_dest and settle in formation
    step_ticks(&mut app, 240);

    let positions: Vec<Vec2> = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<FleetUnit>>();
        q.iter(app.world()).map(|p| p.0).collect()
    };
    assert_eq!(positions.len(), 4);

    for pos in &positions {
        let dist = pos.distance(target_dest);
        assert!(
            dist < 140.0,
            "Ordered fleet unit should converge near destination (dist={dist})"
        );
    }

    // Verify units spread out cleanly without stacking on one pixel
    for i in 0..positions.len() {
        for j in (i + 1)..positions.len() {
            let sep = positions[i].distance(positions[j]);
            assert!(
                sep > 35.0,
                "Ordered fleet units {i} and {j} must not stack (sep={sep})"
            );
        }
    }
}

#[test]
fn test_issue_attack_move_engages_hostile_en_route() {
    let mut app = build_headless_sim_app(0xF1EE_0011);
    clear_all_aliens(&mut app);

    let start_pos = Vec2::new(1_000.0, 1_200.0);
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = start_pos;
    }
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
    }

    for _ in 0..4 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let unit_ids: Vec<u64> = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.iter(app.world()).map(|u| u.id).collect()
    };

    // Place an enemy directly along the path between start_pos (1000, 1200) and destination (1800, 1200)
    let enemy_pos = Vec2::new(1_400.0, 1_200.0);
    let alien = app
        .world_mut()
        .spawn((
            Alien {
                id: 9101,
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
            Position2D(enemy_pos),
            Transform::from_xyz(enemy_pos.x, enemy_pos.y, 5.0),
            Health {
                current: 2_000.0,
                max: 2_000.0,
            },
            Shield {
                current: 1_000.0,
                max: 1_000.0,
            },
            FireCooldown(20.0),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 20.0,
            },
        ))
        .id();

    let final_dest = Vec2::new(1_800.0, 1_200.0);
    app.world_mut().write_message(IssueFleetOrderMessage {
        unit_ids,
        order_kind: FleetOrderCommand::AttackMove(final_dest),
    });

    step_ticks(&mut app, 1);
    {
        let events = app.world().resource::<Messages<FleetOrderIssuedMessage>>();
        let mut cursor = events.get_cursor();
        assert!(
            cursor
                .read(events)
                .any(|m| m.is_attack && m.unit_count == 4),
            "AttackMove must emit FleetOrderIssuedMessage with is_attack=true"
        );
    }

    let mut alien_destroyed = false;
    for _ in 0..360 {
        app.update();
        if app.world().get_entity(alien).is_err() {
            alien_destroyed = true;
            break;
        }
    }
    assert!(
        alien_destroyed,
        "AttackMove fleet units must engage and destroy hostile en route"
    );

    // Continue marching to final destination after destroying the alien
    step_ticks(&mut app, 240);
    let avg_x: f32 = {
        let mut q = app
            .world_mut()
            .query_filtered::<&Position2D, With<FleetUnit>>();
        let positions: Vec<Vec2> = q.iter(app.world()).map(|p| p.0).collect();
        positions.iter().map(|p| p.x).sum::<f32>() / positions.len() as f32
    };
    assert!(
        (avg_x - final_dest.x).abs() < 150.0,
        "Fleet should resume marching to AttackMove destination after kill (avg_x={avg_x})"
    );
}

#[test]
fn test_focus_target_concentrates_fire_on_specific_enemy() {
    let mut app = build_headless_sim_app(0xF1EE_0012);
    clear_all_aliens(&mut app);

    let flagship_pos = Vec2::new(1_200.0, 1_200.0);
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = flagship_pos;
    }
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 500;
    }

    // Recruit 3 Vanguards
    for _ in 0..3 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let unit_ids: Vec<u64> = {
        let mut q = app.world_mut().query::<&FleetUnit>();
        q.iter(app.world()).map(|u| u.id).collect()
    };

    // Spawn a closer decoy alien to the LEFT (-160px) and a farther target alien to the RIGHT (+260px)
    let near_alien_pos = flagship_pos + Vec2::new(-160.0, 0.0);
    let far_alien_pos = flagship_pos + Vec2::new(260.0, 0.0);

    let near_alien = app
        .world_mut()
        .spawn((
            Alien {
                id: 9201,
                alien_type: AlienType::Juggernaut,
                behavior: AlienBehavior::Wandering,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: alien_hit_radius(AlienType::Juggernaut),
                is_targetable: true,
            },
            Position2D(near_alien_pos),
            Transform::from_xyz(near_alien_pos.x, near_alien_pos.y, 5.0),
            Health {
                current: 25_000.0,
                max: 25_000.0,
            },
            Shield {
                current: 20_000.0,
                max: 20_000.0,
            },
            FireCooldown(30.0),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 30.0,
            },
        ))
        .id();

    let far_alien = app
        .world_mut()
        .spawn((
            Alien {
                id: 9202,
                alien_type: AlienType::Juggernaut,
                behavior: AlienBehavior::Wandering,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: alien_hit_radius(AlienType::Juggernaut),
                is_targetable: true,
            },
            Position2D(far_alien_pos),
            Transform::from_xyz(far_alien_pos.x, far_alien_pos.y, 5.0),
            Health {
                current: 25_000.0,
                max: 25_000.0,
            },
            Shield {
                current: 20_000.0,
                max: 20_000.0,
            },
            FireCooldown(30.0),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 30.0,
            },
        ))
        .id();

    // Order all 3 Vanguards to FocusTarget on the FARTHER alien
    app.world_mut().write_message(IssueFleetOrderMessage {
        unit_ids,
        order_kind: FleetOrderCommand::FocusTarget(far_alien),
    });

    step_ticks(&mut app, 90);

    let far_hp = app.world().get::<Health>(far_alien).unwrap().current;
    let far_sh = app.world().get::<Shield>(far_alien).unwrap().current;
    let far_dmg = (25_000.0 - far_hp) + (20_000.0 - far_sh);

    let near_hp = app.world().get::<Health>(near_alien).unwrap().current;
    let near_sh = app.world().get::<Shield>(near_alien).unwrap().current;
    let near_dmg = (25_000.0 - near_hp) + (20_000.0 - near_sh);

    assert!(
        far_dmg >= 1_500.0,
        "FocusTarget units must concentrate fire on the focused enemy (far_dmg={far_dmg})"
    );
    assert!(
        far_dmg > near_dmg,
        "Focused enemy should take more damage than unfocused closer enemy (far_dmg={far_dmg}, near_dmg={near_dmg})"
    );
}
