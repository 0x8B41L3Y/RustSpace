//! Headless integration tests for Economy, Compact 12-Item Loadout, Reactor Power Grid,
//! Upgrades, Ammo Packs, Decoupled Weapon Emitters, and Decoupled Shield Modulators.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::config::{BASE_SAFE_ZONE, alien_hit_radius};
use domain::models::{
    AlienBehavior, AlienType, AmmoPackKind, Faction, LaserAmmoType, ShieldModulatorId,
    WeaponEmitterId,
};
use domain::progression::ShipHullId;
use sim::{
    Alien, AlienWander, AmmoStock, Combatant, CycleWeaponEmitterMessage, DevCommandMessage,
    FireCooldown, Health, LaserProjectile, Player, PlayerInput, PlayerLoadout, PlayerProgression,
    Position2D, PurchaseAmmoPackMessage, PurchaseItemMessage, PurchaseReactorMessage,
    PurchaseShieldModulatorMessage, PurchaseShipHullMessage, PurchaseWeaponEmitterMessage,
    SIM_FIXED_HZ, SelectShieldModulatorMessage, SelectWeaponEmitterMessage, Shield, SimPaused,
    SimPlugin, StatusEffects, ThornsArcMessage, ToggleEquipMessage, UpgradeItemMessage,
    to_bevy_vec2,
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
    let existing: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in existing {
        app.world_mut().despawn(e);
    }
}

#[test]
fn test_purchase_auto_equips_pure_hardware_without_changing_emitter_or_modulator() {
    let mut app = build_headless_sim_app(0xE001_0001);

    // Pause simulation (as if Station Shop modal is open) and grant credits via Dev command
    app.world_mut().resource_mut::<SimPaused>().0 = true;
    app.world_mut()
        .write_message(DevCommandMessage::AddResources {
            credits: 1_500_000,
            scrap: 100,
        });
    // Buy Heavy Laser (las_3: 160k C, 600 dmg, 32 MW) and Heavy Shield Generator (shd_3: 180k C, 28k shield, 30 MW)
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "las_3".to_string(),
    });
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_3".to_string(),
    });
    step_ticks(&mut app, 1);

    let loadout = app.world().resource::<PlayerLoadout>();
    assert!(loadout.is_equipped("las_3"), "las_3 should auto-equip");
    assert!(loadout.is_equipped("shd_3"), "shd_3 should auto-equip");
    assert_eq!(loadout.active_weapon_emitter, WeaponEmitterId::Pulse);
    assert_eq!(
        loadout.active_shield_modulator,
        ShieldModulatorId::Deflector
    );
    assert!((loadout.stats.total_damage_bonus - 600.0).abs() < 1e-3);
    assert!((loadout.stats.total_shield_bonus - 28_000.0).abs() < 1e-3);
    assert!((loadout.stats.total_power_draw - 62.0).abs() < 1e-3);
    assert_eq!(loadout.thorns_damage_ratio(), 0.0);

    // Player Shield.max should have expanded from 6,000 to 34,000
    let mut pq = app.world_mut().query_filtered::<&Shield, With<Player>>();
    let shield = pq.single(app.world()).unwrap();
    assert!((shield.max - 34_000.0).abs() < 1e-3);
}

#[test]
fn test_reactor_power_limit_and_core_upgrade() {
    let mut app = build_headless_sim_app(0xE001_0002);

    // Grant abundant credits on starter DartMk1 (2L / 2G, 100 MW)
    app.world_mut().resource_mut::<PlayerProgression>().credits = 5_000_000;

    // Buy las_4 (46 MW) + las_3 (32 MW) = 78 MW (fits within 100 MW)
    for id in ["las_4", "las_3"] {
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
    assert!((draw_before - 78.0).abs() < 1e-3);

    // Buy shd_4 (44 MW): 78 + 44 = 122 MW > 100 MW -> purchased into inventory, NOT auto-equipped
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "shd_4".to_string(),
    });
    step_ticks(&mut app, 1);

    assert!(app.world().resource::<PlayerLoadout>().owns_item("shd_4"));
    assert!(
        !app.world().resource::<PlayerLoadout>().is_equipped("shd_4"),
        "shd_4 must not auto-equip when exceeding 100 MW reactor capacity"
    );

    // Manual equip attempt must also be rejected
    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "shd_4".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(!app.world().resource::<PlayerLoadout>().is_equipped("shd_4"));

    // Purchase Reactor Core Mk-I (+25 MW -> 125 MW total) and now equip shd_4 (78 + 44 = 122 MW)
    app.world_mut().write_message(PurchaseReactorMessage {
        reactor_id: "reactor_1".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!((app.world().resource::<PlayerLoadout>().max_power_capacity() - 125.0).abs() < 1e-3);

    app.world_mut().write_message(ToggleEquipMessage {
        item_id: "shd_4".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(
        app.world().resource::<PlayerLoadout>().is_equipped("shd_4"),
        "shd_4 should equip cleanly once Reactor Core Mk-I expands capacity to 125 MW"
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

    // Buy las_1 (180 dmg, Tier 1)
    app.world_mut().write_message(PurchaseItemMessage {
        item_id: "las_1".to_string(),
    });
    step_ticks(&mut app, 1);
    assert!(
        (app.world()
            .resource::<PlayerLoadout>()
            .stats
            .total_damage_bonus
            - 180.0)
            .abs()
            < 1e-3
    );

    // Upgrade las_1 (+15% -> 207 dmg, Tier 2, costs 25 Scrap + 5,000 Credits)
    let credits_before = app.world().resource::<PlayerProgression>().credits;
    app.world_mut().write_message(UpgradeItemMessage {
        item_id: "las_1".to_string(),
    });
    step_ticks(&mut app, 1);

    let loadout = app.world().resource::<PlayerLoadout>();
    let las_1 = loadout.inventory.iter().find(|i| i.id == "las_1").unwrap();
    assert_eq!(las_1.tier, 2);
    assert!((loadout.stats.total_damage_bonus - 207.0).abs() < 1e-3);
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
fn test_decoupled_weapon_emitters_unlock_selection_cycling_and_cadence() {
    let mut app = build_headless_sim_app(0xE001_0004);
    clear_all_aliens(&mut app);

    // Default state: only Pulse unlocked; selecting locked emitters is ignored
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_weapon_emitter, WeaponEmitterId::Pulse);
        assert_eq!(
            loadout.unlocked_weapon_emitters,
            vec![WeaponEmitterId::Pulse]
        );
    }
    app.world_mut().write_message(SelectWeaponEmitterMessage {
        emitter: WeaponEmitterId::Railgun,
    });
    app.world_mut().write_message(CycleWeaponEmitterMessage);
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_weapon_emitter,
        WeaponEmitterId::Pulse
    );

    // Buy AegisTitan + all 4 lasers: damage scales monotonically, active emitter stays Pulse
    app.world_mut().resource_mut::<PlayerProgression>().credits = 5_000_000;
    app.world_mut().write_message(PurchaseShipHullMessage {
        hull: ShipHullId::AegisTitan,
    });
    step_ticks(&mut app, 1);

    let mut prev_dmg = 0.0_f32;
    for id in ["las_1", "las_2", "las_3", "las_4"] {
        app.world_mut().write_message(PurchaseItemMessage {
            item_id: id.to_string(),
        });
        step_ticks(&mut app, 1);
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(loadout.stats.total_damage_bonus > prev_dmg);
        prev_dmg = loadout.stats.total_damage_bonus;
        assert_eq!(
            loadout.active_weapon_emitter,
            WeaponEmitterId::Pulse,
            "equipping lasers must never alter the active weapon emitter"
        );
    }

    // Purchase Flak (20k) and Railgun (150k) — Mortar stays locked
    let credits_before = app.world().resource::<PlayerProgression>().credits;
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Flak,
    });
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before - 20_000
    );
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_weapon_emitter,
        WeaponEmitterId::Flak
    );

    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Railgun,
    });
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before - 20_000 - 150_000
    );
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_weapon_emitter,
        WeaponEmitterId::Railgun
    );

    // Cycling visits only unlocked emitters: Railgun -> Pulse -> Flak -> Railgun (skips locked Mortar)
    for expected in [
        WeaponEmitterId::Pulse,
        WeaponEmitterId::Flak,
        WeaponEmitterId::Railgun,
    ] {
        app.world_mut().write_message(CycleWeaponEmitterMessage);
        step_ticks(&mut app, 1);
        assert_eq!(
            app.world()
                .resource::<PlayerLoadout>()
                .active_weapon_emitter,
            expected
        );
    }

    // Unlock Mortar (60k) too and verify distinct fire cooldowns across all 4 emitters
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Mortar,
    });
    step_ticks(&mut app, 1);

    // Place player in open space to fire each emitter and inspect FireCooldown
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
    }
    let expected_cooldowns = [
        (WeaponEmitterId::Pulse, 0.50_f32),
        (WeaponEmitterId::Flak, 0.50_f32),
        (WeaponEmitterId::Mortar, 0.625_f32),
        (WeaponEmitterId::Railgun, 0.725_f32),
    ];
    for (emitter, expected_cd) in expected_cooldowns {
        app.world_mut()
            .write_message(SelectWeaponEmitterMessage { emitter });
        step_ticks(&mut app, 1);
        {
            let mut q = app
                .world_mut()
                .query_filtered::<&mut FireCooldown, With<Player>>();
            q.single_mut(app.world_mut()).unwrap().0 = 0.0;
        }
        {
            let mut input = app.world_mut().resource_mut::<PlayerInput>();
            input.aim_world_pos = Vec2::new(2500.0, 2000.0);
            input.fire_primary = true;
        }
        step_ticks(&mut app, 1);
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;

        let cd = {
            let mut q = app
                .world_mut()
                .query_filtered::<&FireCooldown, With<Player>>();
            q.single(app.world()).unwrap().0
        };
        assert!(
            (cd - expected_cd).abs() < 0.02,
            "Emitter {emitter:?} expected cooldown ~{expected_cd}s, got {cd}s"
        );
    }
}

#[test]
fn test_shield_modulators_reactive_thorns_deflector_and_bulwark_behaviors() {
    let mut app = build_headless_sim_app(0xE001_0005);
    clear_all_aliens(&mut app);

    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = Vec2::new(2000.0, 2000.0);
    }

    // 1. Default Deflector: 2.0s regen delay, 0% thorns, 60% absorption
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(
            loadout.active_shield_modulator,
            ShieldModulatorId::Deflector
        );
        assert!((loadout.effective_regen_delay_ms() - 2_000.0).abs() < 1e-3);
        assert!((loadout.shield_damage_ratio() - 0.60).abs() < 1e-4);
        assert_eq!(loadout.thorns_damage_ratio(), 0.0);
    }

    // Unlock Reactive (35k) while out of combat -> activates immediately (25% thorns, 5.0s regen)
    app.world_mut().resource_mut::<PlayerProgression>().credits = 1_000_000;
    app.world_mut()
        .write_message(PurchaseShieldModulatorMessage {
            modulator: ShieldModulatorId::Reactive,
        });
    step_ticks(&mut app, 1);
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_shield_modulator, ShieldModulatorId::Reactive);
        assert!((loadout.thorns_damage_ratio() - 0.25).abs() < 1e-4);
        assert!((loadout.effective_regen_delay_ms() - 5_000.0).abs() < 1e-3);
    }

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

    // Attacker should have taken 25% of 2,000 = 500 thorns damage
    let hp_after = app.world().get::<Health>(attacker).unwrap().current;
    let sh_after = app.world().get::<Shield>(attacker).unwrap().current;
    let total_lost = (25_000.0 - hp_after) + (20_000.0 - sh_after);
    assert!(
        (total_lost - 500.0).abs() < 1.0,
        "Expected 500 thorns retaliation damage (25% of 2000), got {total_lost}"
    );
    assert!(
        !app.world()
            .resource::<Messages<ThornsArcMessage>>()
            .is_empty(),
        "ThornsArcMessage should have been emitted on Reactive shield retaliation"
    );

    // 2. Combat lock is now active (just took damage)!
    // Purchasing Bulwark while in combat unlocks it, but MUST NOT activate it yet.
    app.world_mut()
        .write_message(PurchaseShieldModulatorMessage {
            modulator: ShieldModulatorId::Bulwark,
        });
    step_ticks(&mut app, 1);
    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert!(loadout.owns_shield_modulator(ShieldModulatorId::Bulwark));
        assert_eq!(
            loadout.active_shield_modulator,
            ShieldModulatorId::Reactive,
            "purchasing Bulwark in combat must not auto-activate"
        );
    }

    // Attempting to switch to Bulwark while still < 5.0s after damage is rejected
    app.world_mut().write_message(SelectShieldModulatorMessage {
        modulator: ShieldModulatorId::Bulwark,
    });
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_shield_modulator,
        ShieldModulatorId::Reactive
    );

    // Despawn attacker, wait 5.1s (306 ticks) out of combat -> switching to Bulwark now succeeds!
    app.world_mut().despawn(attacker);
    step_ticks(&mut app, 306);

    // Record current shield right before switching into Bulwark to verify NO FREE SHIELD HP exploit
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<&mut Shield, With<Player>>();
        pq.single_mut(app.world_mut()).unwrap().current = 4_000.0;
    }
    app.world_mut().write_message(SelectShieldModulatorMessage {
        modulator: ShieldModulatorId::Bulwark,
    });
    step_ticks(&mut app, 1);

    {
        let loadout = app.world().resource::<PlayerLoadout>();
        assert_eq!(loadout.active_shield_modulator, ShieldModulatorId::Bulwark);
        assert!((loadout.effective_regen_delay_ms() - 8_000.0).abs() < 1e-3);
        assert!((loadout.shield_damage_ratio() - 0.80).abs() < 1e-4);
    }
    {
        let mut pq = app.world_mut().query_filtered::<&Shield, With<Player>>();
        let sh = pq.single(app.world()).unwrap();
        // Base shield 6,000 * 1.30 = 7,800 max; current must NOT jump up (no free HP)
        assert!((sh.max - 7_800.0).abs() < 1e-2);
        assert!(
            sh.current <= 4_010.0,
            "switching into Bulwark must not grant free shield HP, got {}",
            sh.current
        );
    }

    // Fill shield to 7,800 and take a 1,000 damage hit -> Bulwark absorbs 80% (800 shd, 200 hp)
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Health, &mut Shield), With<Player>>();
        let (mut hp, mut sh) = pq.single_mut(app.world_mut()).unwrap();
        hp.current = hp.max;
        sh.current = sh.max;
    }
    app.world_mut().spawn((
        LaserProjectile {
            faction: Faction::Enemy,
            owner_entity: None,
            ammo_type: LaserAmmoType::Plasma,
            angle: std::f32::consts::PI,
            speed: 600.0,
            traveled: 0.0,
            max_range: 500.0,
            damage: 1_000.0,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(Vec2::new(2020.0, 2000.0)),
        Transform::from_xyz(2020.0, 2000.0, 8.0),
    ));
    step_ticks(&mut app, 2);
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&Health, &Shield), With<Player>>();
        let (hp, sh) = pq.single(app.world()).unwrap();
        assert!(
            ((hp.max - hp.current) - 200.0).abs() < 1.0,
            "Bulwark should pass 20% (200) to HP, got {}",
            hp.max - hp.current
        );
        assert!(
            ((sh.max - sh.current) - 800.0).abs() < 1.0,
            "Bulwark should absorb 80% (800) on shield, got {}",
            sh.max - sh.current
        );
    }

    // Now in combat again, move into Base Safe Zone -> switching off Bulwark is immediately allowed
    // and clamps current_shield down to Deflector's 6,000 max!
    {
        let mut pq = app
            .world_mut()
            .query_filtered::<(&mut Position2D, &mut Shield), With<Player>>();
        let (mut pos, mut sh) = pq.single_mut(app.world_mut()).unwrap();
        pos.0 = to_bevy_vec2(BASE_SAFE_ZONE.center());
        sh.current = 7_500.0;
    }
    app.world_mut().write_message(SelectShieldModulatorMessage {
        modulator: ShieldModulatorId::Deflector,
    });
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_shield_modulator,
        ShieldModulatorId::Deflector
    );
    {
        let mut pq = app.world_mut().query_filtered::<&Shield, With<Player>>();
        let sh = pq.single(app.world()).unwrap();
        assert!((sh.max - 6_000.0).abs() < 1e-2);
        assert!((sh.current - 6_000.0).abs() < 1e-2);
    }
}
