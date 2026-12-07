//! Headless integration tests for Economy, Loadout, Reactor Power Grid, Upgrades,
//! Ammo Packs, Pause, and Reactive Shield Thorns retaliation.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::alien_hit_radius;
use domain::models::{
    AlienBehavior, AlienType, AmmoPackKind, Faction, LaserAmmoType, WeaponArchetype,
};
use sim::{
    Alien, AlienWander, AmmoStock, Combatant, DevCommandMessage, FireCooldown, Health,
    LaserProjectile, Player, PlayerInput, PlayerLoadout, PlayerProgression, Position2D,
    PurchaseAmmoPackMessage, PurchaseItemMessage, PurchaseReactorMessage, SIM_FIXED_HZ, Shield,
    SimPaused, SimPlugin, StatusEffects, ThornsArcMessage, ToggleEquipMessage, UpgradeItemMessage,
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
fn test_purchase_auto_equips_and_updates_combat_stats() {
    let mut app = build_headless_sim_app(0xE001_0001);

    // Pause simulation (as if Station Shop modal is open) and grant credits via Dev command
    app.world_mut().resource_mut::<SimPaused>().0 = true;
    app.world_mut()
        .write_message(DevCommandMessage::AddResources {
            credits: 500_000,
            scrap: 100,
        });
    // Buy Railgun (las_6: 200k C, 300 dmg, 14 MW) and Reactive Shield (shd_3: 50k C, 7500 shield, 7 MW)
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "las_6".to_string(),
    });
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_3".to_string(),
    });
    step_ticks(&mut app, 1);

    let loadout = app.world().resource::<PlayerLoadout>();
    assert!(loadout.is_equipped("las_6"), "las_6 should auto-equip");
    assert!(loadout.is_equipped("shd_3"), "shd_3 should auto-equip");
    assert_eq!(
        loadout.stats.dominant_weapon_archetype,
        WeaponArchetype::Railgun
    );
    assert!((loadout.stats.total_damage_bonus - 300.0).abs() < 1e-3);
    assert!((loadout.stats.total_shield_bonus - 7_500.0).abs() < 1e-3);
    assert!((loadout.stats.total_power_draw - 21.0).abs() < 1e-3);
    assert!(loadout.stats.thorns_damage_ratio > 0.0);

    // Player Shield.max should have expanded from 6,000 to 13,500
    let mut pq = app.world_mut().query_filtered::<&Shield, With<Player>>();
    let shield = pq.single(app.world()).unwrap();
    assert!((shield.max - 13_500.0).abs() < 1e-3);
}

#[test]
fn test_reactor_power_limit_and_core_upgrade() {
    let mut app = build_headless_sim_app(0xE001_0002);

    // Grant abundant credits
    app.world_mut().resource_mut::<PlayerProgression>().credits = 15_000_000;

    // Buy heavy items drawing 22 + 18 + 16 + 14 + 22 = 92 MW (fits within 100 MW)
    for id in ["las_9", "las_8", "las_7", "las_6", "shd_9"] {
        app.world_mut().write_message(PurchaseItemMessage {
            item_id: id.to_string(),
        });
    }
    step_ticks(&mut app, 1);

    let draw_before = app
        .world()
        .resource::<PlayerLoadout>()
        .stats
        .total_power_draw;
    assert!((draw_before - 92.0).abs() < 1e-3);

    // Buy shd_8 (18 MW): 92 + 18 = 110 MW > 100 MW -> purchased into inventory, NOT auto-equipped
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_8".to_string(),
    });
    step_ticks(&mut app, 1);

    assert!(app.world().resource::<PlayerLoadout>().owns_item("shd_8"));
    assert!(
        !app.world().resource::<PlayerLoadout>().is_equipped("shd_8"),
        "shd_8 must not auto-equip when exceeding 100 MW reactor capacity"
    );

    // Manual equip attempt must also be rejected
    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "shd_8".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(!app.world().resource::<PlayerLoadout>().is_equipped("shd_8"));

    // Purchase Reactor Core Mk-I (+25 MW -> 125 MW total) and now equip shd_8
    app.world_mut().write_message(PurchaseReactorMessage {
        reactor_id: "reactor_1".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!((app.world().resource::<PlayerLoadout>().max_power_capacity() - 125.0).abs() < 1e-3);

    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "shd_8".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(
        app.world().resource::<PlayerLoadout>().is_equipped("shd_8"),
        "shd_8 should equip cleanly once Reactor Core Mk-I expands capacity to 125 MW"
    );
}

#[test]
fn test_scrap_upgrade_and_ammo_pack_purchase() {
    let mut app = build_headless_sim_app(0xE001_0003);

    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 100;
    }

    // Buy las_1 (100 dmg, Tier 1)
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "las_1".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(
        (app.world()
            .resource::<PlayerLoadout>()
            .stats
            .total_damage_bonus
            - 100.0)
            .abs()
            < 1e-3
    );

    // Upgrade las_1 (+15% -> 115 dmg, Tier 2, costs 25 Scrap + 5,000 Credits)
    let credits_before = app.world().resource::<PlayerProgression>().credits;
    app.world_mut().write_message(UpgradeItemMessage {
        item_id: "las_1".to_string(),
    });
    step_ticks(&mut app, 1);

    let loadout = app.world().resource::<PlayerLoadout>();
    let las_1 = loadout.inventory.iter().find(|i| i.id == "las_1").unwrap();
    assert_eq!(las_1.tier, 2);
    assert!((loadout.stats.total_damage_bonus - 115.0).abs() < 1e-3);
    assert_eq!(app.world().resource::<PlayerProgression>().scrap, 75);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before - 5_000
    );

    // Deplete rockets & cryo, then purchase packs
    {
        let mut ammo = app.world_mut().resource_mut::<AmmoStock>();
        ammo.rockets = 0;
        ammo.cryo = 10;
    }
    let credits_before_packs = app.world().resource::<PlayerProgression>().credits;
    app.world_mut().write_message(PurchaseAmmoPackMessage {
        pack: AmmoPackKind::Rockets,
    });
    app.world_mut().write_message(PurchaseAmmoPackMessage {
        pack: AmmoPackKind::Cryo,
    });
    step_ticks(&mut app, 1);

    let ammo = app.world().resource::<AmmoStock>();
    assert_eq!(ammo.rockets, 25);
    assert_eq!(ammo.cryo, 110);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before_packs - 3_000 - 2_500
    );
}

#[test]
fn test_reactive_shield_thorns_retaliation() {
    let mut app = build_headless_sim_app(0xE001_0004);

    // Clear default aliens and place player in open space
    let existing: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in existing {
        app.world_mut().despawn(e);
    }

    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
    }

    // Buy & auto-equip Reactive Shield shd_8 (15% thorns)
    app.world_mut().resource_mut::<PlayerProgression>().credits = 2_000_000;
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_8".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<PlayerLoadout>()
            .stats
            .thorns_damage_ratio
            > 0.14
    );

    // Spawn a nearby attacker within 600px and an incoming alien laser about to hit player
    let attacker = app
        .world_mut()
        .spawn((
            Alien {
                id: 999,
                alien_type: AlienType::Juggernaut,
                behavior: AlienBehavior::Chasing,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: alien_hit_radius(AlienType::Juggernaut),
                is_targetable: true,
            },
            Position2D(Vec2::new(2250.0, 2000.0)),
            Transform::from_xyz(2250.0, 2000.0, 5.0),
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

    app.world_mut().spawn((
        LaserProjectile {
            faction: Faction::Enemy,
            owner_entity: Some(attacker),
            ammo_type: LaserAmmoType::Acid,
            angle: std::f32::consts::PI,
            speed: 600.0,
            traveled: 0.0,
            max_range: 500.0,
            damage: 2_000.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(Vec2::new(2020.0, 2000.0)),
        Transform::from_xyz(2020.0, 2000.0, 8.0),
    ));

    step_ticks(&mut app, 2);

    // Attacker should have taken 15% of 2,000 = 300 thorns damage (180 shield, 120 hp)
    let hp_after = app.world().get::<Health>(attacker).unwrap().current;
    let sh_after = app.world().get::<Shield>(attacker).unwrap().current;
    let total_lost = (25_000.0 - hp_after) + (20_000.0 - sh_after);
    assert!(
        (total_lost - 300.0).abs() < 1.0,
        "Expected 300 thorns retaliation damage, got {total_lost}"
    );

    // Verify ThornsArcMessage was emitted
    let msgs = app.world().resource::<Messages<ThornsArcMessage>>();
    assert!(
        !msgs.is_empty(),
        "ThornsArcMessage should have been emitted on Reactive shield retaliation"
    );
}

#[test]
fn test_equip_clears_weapon_archetype_override() {
    let mut app = build_headless_sim_app(0xE001_0005);

    app.world_mut().resource_mut::<PlayerProgression>().credits = 500_000;
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .weapon_archetype_override = Some(WeaponArchetype::Mortar);

    // Purchasing and auto-equipping a laser clears weapon_archetype_override
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "las_6".to_string(),
    });
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world()
            .resource::<PlayerInput>()
            .weapon_archetype_override,
        None
    );

    // Setting override again and unequipping via ToggleEquipMessage also clears it
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .weapon_archetype_override = Some(WeaponArchetype::Flak);
    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "las_6".to_string(),
    });
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world()
            .resource::<PlayerInput>()
            .weapon_archetype_override,
        None
    );
}
