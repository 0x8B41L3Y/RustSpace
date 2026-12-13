//! Headless integration tests for Playable Ship Hulls, Hull Perks, Safe Hull-Swap
//! Overflow Trimming, and Permanent Ship System Upgrades.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::{BASE_SAFE_ZONE, alien_hit_radius};
use domain::loot::{LootKind, LootReward};
use domain::models::{AlienBehavior, AlienType, Faction, ShieldModulatorId, WeaponEmitterId};
use domain::progression::{ShipHullId, ShipUpgradeKind};
use sim::{
    AbilityCooldowns, Alien, AlienWander, AmmoStock, Combatant, FireCooldown, Health, HomingRocket,
    LaserProjectile, LootPickup, Player, PlayerDashMessage, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, PurchaseAutoRocketCpuMessage, PurchaseItemMessage,
    PurchaseReactorMessage, PurchaseShieldModulatorMessage, PurchaseShipHullMessage,
    PurchaseSystemUpgradeMessage, PurchaseWeaponEmitterMessage, SIM_FIXED_HZ,
    SelectShipHullMessage, Shield, ShipHullChangedMessage, SimPlugin, StatusEffects,
    ToggleAutoRocketCpuMessage, to_bevy_vec2,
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

#[test]
fn test_purchase_and_switch_ship_hulls_applies_perks_and_trims_overflow() {
    let mut app = build_headless_sim_app(0x9001_0001);

    app.world_mut().resource_mut::<PlayerProgression>().credits = 5_000_000;
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::AegisTitan,
    });
    step_ticks(&mut app, 1);

    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_hull, ShipHullId::AegisTitan);
        assert!(loadout.owns_hull(ShipHullId::AegisTitan));
        assert!(loadout.max_power_capacity() >= 185.0);
    }

    let hull_msgs: Vec<ShipHullChangedMessage> = app
        .world()
        .resource::<Messages<ShipHullChangedMessage>>()
        .iter_current_update_messages()
        .copied()
        .collect();
    assert_eq!(hull_msgs.len(), 1);
    assert_eq!(hull_msgs[0].hull, ShipHullId::AegisTitan);

    let max_hp = {
        let mut pq = app.world_mut().query_filtered::<&Health, With<Player>>();
        pq.single(app.world()).unwrap().max
    };
    assert!(
        max_hp >= 32_000.0,
        "AegisTitan max HP should be >= 32,000, got {max_hp}"
    );

    // Firing Homing Rockets on AegisTitan must consume & launch 5 rockets instead of 3
    let rockets_before = app.world().resource::<AmmoStock>().rockets;
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .launch_rockets_pressed = true;
    step_ticks(&mut app, 1);

    let rockets_after = app.world().resource::<AmmoStock>().rockets;
    let active_rockets = app
        .world_mut()
        .query::<&HomingRocket>()
        .iter(app.world())
        .count();
    assert_eq!(rockets_before - rockets_after, 5);
    assert_eq!(active_rockets, 5);

    // Unlock & activate Mortar emitter + Bulwark modulator, plus Reactor Core Mk-III (+100 MW)
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Mortar,
    });
    app.world_mut()
        .write_message(PurchaseShieldModulatorMessage {
            modulator: ShieldModulatorId::Bulwark,
        });
    app.world_mut().write_message(PurchaseReactorMessage {
        reactor_id: "reactor_3".to_string(),
    });
    step_ticks(&mut app, 1);

    // Buy & auto-equip 4 lasers and 5 generators on AegisTitan (4L / 5G, 285 MW)
    for id in [
        "las_1", "las_2", "las_3", "las_4", "shd_1", "shd_2", "shd_3", "shd_4", "spd_1",
    ] {
        app.world_mut().write_message(PurchaseItemMessage {
            item_id: id.to_string(),
        });
    }
    step_ticks(&mut app, 1);
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.equipped_lasers.len(), 4);
        assert_eq!(loadout.equipped_generators.len(), 5);
    }

    // Switch back to starter DartMk1 (2L / 2G, 200 MW with Reactor Core Mk-III) -> trims overflow safely
    app.world_mut().write_message(SelectShipHullMessage {
        hull: ShipHullId::DartMk1,
    });
    step_ticks(&mut app, 1);

    let loadout = app.world().resource::<PlayerLoadout>();
    assert_eq!(loadout.active_hull, ShipHullId::DartMk1);
    assert!(
        loadout.equipped_lasers.len() <= 2,
        "equipped lasers must be trimmed to DartMk1's 2 slots"
    );
    assert!(
        loadout.equipped_generators.len() <= 2,
        "equipped generators must be trimmed to DartMk1's 2 slots"
    );
    assert!(
        loadout.stats.total_power_draw <= loadout.max_power_capacity() + 1e-4,
        "power draw must fit within DartMk1's reactor capacity"
    );
    assert_eq!(
        loadout.inventory.len(),
        9,
        "all 9 items must remain safely in inventory"
    );
    assert_eq!(
        loadout.active_weapon_emitter,
        WeaponEmitterId::Mortar,
        "hull swap must not alter active Weapon Emitter"
    );
    assert_eq!(
        loadout.active_shield_modulator,
        ShieldModulatorId::Bulwark,
        "hull swap must not alter active Shield Modulator"
    );
}

#[test]
fn test_valkyrie_dash_cooldown_and_bastion_damage_perk() {
    let mut app = build_headless_sim_app(0x9001_0002);

    // Clear initial aliens
    let old_aliens: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in old_aliens {
        app.world_mut().despawn(e);
    }

    app.world_mut().resource_mut::<PlayerProgression>().credits = 1_000_000;
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::Valkyrie,
    });
    step_ticks(&mut app, 1);

    // Place player in open space and dash once
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
    }
    app.world_mut().resource_mut::<PlayerInput>().move_axis = Vec2::X;
    app.world_mut().resource_mut::<PlayerInput>().dash_pressed = true;
    step_ticks(&mut app, 1);

    // Advance 2.1 seconds (126 ticks): Valkyrie cooldown is 3.0 * 0.65 = 1.95s -> ready!
    step_ticks(&mut app, 126);
    app.world_mut().resource_mut::<PlayerInput>().dash_pressed = true;
    step_ticks(&mut app, 1);

    let dash_msgs: Vec<PlayerDashMessage> = app
        .world()
        .resource::<Messages<PlayerDashMessage>>()
        .iter_current_update_messages()
        .copied()
        .collect();
    assert_eq!(
        dash_msgs.len(),
        1,
        "Valkyrie must be able to dash again after ~2.1s (-35% cooldown)"
    );

    // Now buy & equip Bastion (+15% primary weapon damage) and fire at a target dummy
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::Bastion,
    });
    step_ticks(&mut app, 1);

    let player_pos = {
        let mut pq = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>();
        pq.single(app.world()).unwrap().0
    };

    let target = app
        .world_mut()
        .spawn((
            Alien {
                id: 9901,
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
            Position2D(player_pos + Vec2::new(150.0, 0.0)),
            Transform::from_xyz(player_pos.x + 150.0, player_pos.y, 5.0),
            Health {
                current: 25_000.0,
                max: 25_000.0,
            },
            Shield {
                current: 20_000.0,
                max: 20_000.0,
            },
            FireCooldown(10.0),
            StatusEffects::default(),
            AlienWander {
                heading: 0.0,
                retarget_timer: 10.0,
            },
        ))
        .id();

    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.move_axis = Vec2::ZERO;
        input.aim_world_pos = player_pos + Vec2::new(150.0, 0.0);
        input.fire_primary = true;
    }
    step_ticks(&mut app, 1);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    step_ticks(&mut app, 20);

    let hp_lost = 25_000.0 - app.world().get::<Health>(target).unwrap().current;
    let sh_lost = 20_000.0 - app.world().get::<Shield>(target).unwrap().current;
    let total_dmg = hp_lost + sh_lost;
    // Base player damage = 1000; Bastion +15% => 1150 total damage
    assert!(
        (total_dmg - 1_150.0).abs() < 1.0,
        "Bastion primary shot should deal 1,150 damage (+15%), got {total_dmg}"
    );
}

#[test]
fn test_permanent_system_upgrades_expand_ammo_rockets_tractor_and_hull() {
    let mut app = build_headless_sim_app(0x9001_0003);

    // Clear initial loot and aliens
    let old: Vec<Entity> = {
        let mut q = app
            .world_mut()
            .query_filtered::<Entity, Or<(With<LootPickup>, With<Alien>)>>();
        q.iter(app.world()).collect()
    };
    for e in old {
        app.world_mut().despawn(e);
    }

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 500_000;
        prog.scrap = 500;
    }

    let base_hp = {
        let mut pq = app.world_mut().query_filtered::<&Health, With<Player>>();
        pq.single(app.world()).unwrap().max
    };
    let base_plasma_cap = app.world().resource::<AmmoStock>().plasma_capacity;
    let base_rocket_cap = app.world().resource::<AmmoStock>().rockets_capacity;

    for kind in ShipUpgradeKind::all() {
        app.world_mut()
            .write_message(PurchaseSystemUpgradeMessage { kind });
    }
    step_ticks(&mut app, 1);

    let prog_after = *app.world().resource::<PlayerProgression>();
    assert!(prog_after.credits < 500_000);
    assert!(prog_after.scrap < 500);

    let ammo_after = *app.world().resource::<AmmoStock>();
    assert_eq!(ammo_after.plasma_capacity, (base_plasma_cap * 3) / 2); // 1.5x
    assert_eq!(ammo_after.rockets_capacity, 100);
    assert!(ammo_after.rockets_capacity > base_rocket_cap);

    let hp_after = {
        let mut pq = app.world_mut().query_filtered::<&Health, With<Player>>();
        pq.single(app.world()).unwrap().max
    };
    assert!((hp_after - (base_hp + 3_000.0)).abs() < 1e-3);

    // TractorBeamArray Tier 1 expands pull radius from 120px to 185px:
    // a BonusBox at 170px must now be pulled in!
    let player_pos = {
        let mut pq = app
            .world_mut()
            .query_filtered::<&Position2D, With<Player>>();
        pq.single(app.world()).unwrap().0
    };
    let box_entity = app
        .world_mut()
        .spawn((
            LootPickup {
                kind: LootKind::BonusBox,
                reward: LootReward {
                    credits: 500,
                    scrap: 5,
                    ammo: None,
                    rockets: 3,
                },
                lifetime_secs: f32::INFINITY,
                is_being_pulled: false,
            },
            Position2D(player_pos + Vec2::new(170.0, 0.0)),
            Transform::from_xyz(player_pos.x + 170.0, player_pos.y, 4.0),
        ))
        .id();

    step_ticks(&mut app, 1);
    assert!(
        app.world()
            .get::<LootPickup>(box_entity)
            .expect("box should be pulling")
            .is_being_pulled,
        "upgraded TractorBeamArray (185px) must pull a BonusBox at 170px"
    );
}

#[test]
fn test_auto_rocket_cpu_purchase_auto_fire_cooldown_and_guards() {
    let mut app = build_headless_sim_app(0x9001_0004);

    // Clear aliens so nothing interferes with rocket/laser counting
    let old_aliens: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in old_aliens {
        app.world_mut().despawn(e);
    }

    // 1. Starts locked and disabled; toggling before purchase is ignored
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(!loadout.auto_rocket_cpu_unlocked);
        assert!(!loadout.auto_rocket_cpu_enabled);
    }
    app.world_mut().write_message(ToggleAutoRocketCpuMessage);
    step_ticks(&mut app, 1);
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(!loadout.auto_rocket_cpu_unlocked);
        assert!(!loadout.auto_rocket_cpu_enabled);
    }

    // Grant resources and purchase Auto-Rocket CPU (25,000 Credits + 30 Scrap)
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 60_000;
        prog.scrap = 50;
    }
    app.world_mut().write_message(PurchaseAutoRocketCpuMessage);
    step_ticks(&mut app, 1);
    {
        let prog = app.world().resource::<PlayerProgression>();
        assert_eq!(prog.credits, 35_000);
        assert_eq!(prog.scrap, 20);
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(loadout.auto_rocket_cpu_unlocked);
        assert!(loadout.auto_rocket_cpu_enabled);
    }

    // Duplicate purchase is ignored
    app.world_mut().write_message(PurchaseAutoRocketCpuMessage);
    step_ticks(&mut app, 1);
    assert_eq!(app.world().resource::<PlayerProgression>().credits, 35_000);
    assert_eq!(app.world().resource::<PlayerProgression>().scrap, 20);

    // 2. Safe-Zone Guard: firing lasers inside Base Safe Zone does NOT auto-launch rockets
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().0 = to_bevy_vec2(BASE_SAFE_ZONE.center());
    }
    let rockets_in_base_before = app.world().resource::<AmmoStock>().rockets;
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = to_bevy_vec2(BASE_SAFE_ZONE.center()) + Vec2::new(200.0, 0.0);
        input.fire_primary = true;
    }
    step_ticks(&mut app, 1);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    assert_eq!(
        app.world().resource::<AmmoStock>().rockets,
        rockets_in_base_before,
        "Auto-Rocket CPU must not fire inside Base Safe Zone"
    );

    // 3. Outside Base Safe Zone: holding primary fire spawns both laser + rocket salvo,
    // consumes 3 rockets, sets 4.0s cooldown, and auto-launches again once cooldown expires!
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut FireCooldown), With<Player>>();
        let (mut pos, mut cd) = pq.single_mut(app.world_mut()).unwrap();
        pos.0 = Vec2::new(2000.0, 2000.0);
        cd.0 = 0.0;
    }
    let rockets_before = app.world().resource::<AmmoStock>().rockets;
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.aim_world_pos = Vec2::new(2500.0, 2000.0);
        input.fire_primary = true;
    }
    step_ticks(&mut app, 1);
    {
        let rockets_after = app.world().resource::<AmmoStock>().rockets;
        assert_eq!(rockets_before - rockets_after, 3);
        let live_rockets = app
            .world_mut()
            .query::<&HomingRocket>()
            .iter(app.world())
            .count();
        let live_lasers = app
            .world_mut()
            .query::<&LaserProjectile>()
            .iter(app.world())
            .filter(|p| p.faction == Faction::Player)
            .count();
        assert_eq!(live_rockets, 3);
        assert!(live_lasers >= 1);
        let rocket_cd = app
            .world_mut()
            .query_filtered::<&AbilityCooldowns, With<Player>>()
            .single(app.world())
            .unwrap()
            .rocket_remaining;
        assert!(
            rocket_cd > 3.5,
            "expected ~4.0s rocket cooldown, got {rocket_cd}"
        );
    }

    // Keep holding fire_primary for 4.1s (246 ticks) -> second salvo auto-launches automatically
    let rockets_mid = app.world().resource::<AmmoStock>().rockets;
    step_ticks(&mut app, 246);
    assert_eq!(
        rockets_mid - app.world().resource::<AmmoStock>().rockets,
        3,
        "second auto-rocket salvo should launch automatically after cooldown expires"
    );
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;

    // 4. Toggle OFF: stops auto-launches while preserving manual rocket launch
    app.world_mut().write_message(ToggleAutoRocketCpuMessage);
    step_ticks(&mut app, 1);
    assert!(
        !app.world()
            .resource::<PlayerLoadout>()
            .auto_rocket_cpu_enabled
    );

    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut AbilityCooldowns, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().rocket_remaining = 0.0;
    }
    let rockets_off_before = app.world().resource::<AmmoStock>().rockets;
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = true;
    step_ticks(&mut app, 1);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    assert_eq!(
        app.world().resource::<AmmoStock>().rockets,
        rockets_off_before,
        "Auto-Rocket CPU must not auto-launch when toggled OFF"
    );

    // Manual launch still works while toggled OFF
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .launch_rockets_pressed = true;
    step_ticks(&mut app, 1);
    assert_eq!(
        rockets_off_before - app.world().resource::<AmmoStock>().rockets,
        3,
        "manual rocket launch must still work while Auto-Rocket CPU is OFF"
    );

    // 5. Empty-Ammo Guard: toggle back ON with 0 rockets -> lasers still fire cleanly
    app.world_mut().write_message(ToggleAutoRocketCpuMessage);
    step_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<PlayerLoadout>()
            .auto_rocket_cpu_enabled
    );
    app.world_mut().resource_mut::<AmmoStock>().rockets = 0;
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut AbilityCooldowns, &mut FireCooldown), With<Player>>();
        let (mut ab, mut cd) = pq.single_mut(app.world_mut()).unwrap();
        ab.rocket_remaining = 0.0;
        cd.0 = 0.0;
    }
    let plasma_before = app.world().resource::<AmmoStock>().plasma;
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = true;
    step_ticks(&mut app, 1);
    app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    assert!(
        app.world().resource::<AmmoStock>().plasma < plasma_before,
        "primary lasers must continue firing cleanly when rocket ammo is 0"
    );
    assert_eq!(app.world().resource::<AmmoStock>().rockets, 0);
}
