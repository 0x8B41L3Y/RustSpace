mod common;

use bevy::prelude::*;
use domain::defense::{TurretKind, WARP_CORE_POSITION};
use domain::fleet::FleetUnitKind;
use domain::industry::{StructureKind, sector_asteroid_nodes};
use domain::models::{Faction, LaserAmmoType, ShieldModulatorId, WeaponEmitterId};
use domain::quests::{ContextualHintId, QuestId, UiMilestoneKind, quest_definition};
use domain::save::{decode_and_validate_save, encode_save};
use domain::sector::SectorId;
use sim::{
    AbilityCooldowns, Alien, ClaimAllQuestsMessage, ClaimQuestMessage, Combatant, DefenseTurret,
    FireCooldown, FleetOrder, FleetOrderCommand, FleetStance, FleetUnit, Health,
    IssueFleetOrderMessage, IssueStanceOrderMessage, LoadSaveDataMessage, MarkHintSeenMessage,
    OffscreenOreDepositedMessage, PendingQuestToasts, PinQuestMessage,
    PlaceOutpostStructureMessage, PlaceTurretMessage, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, PurchaseShieldModulatorMessage, PurchaseWeaponEmitterMessage,
    QuestState, RecruitFleetUnitMessage, ResetHintsMessage, ResetProgressMessage,
    SectorLiberatedMessage, SetFleetStanceMessage, Shield, UiMilestoneMessage,
    extract_save_data_from_world,
};

use common::{build_headless_sim_app, step_ticks, warp_to_sector};

fn spawn_test_alien(app: &mut App, pos: Vec2, hp: f32, shield: f32) -> Entity {
    app.world_mut()
        .spawn((
            Alien {
                id: 9_001,
                alien_type: domain::models::AlienType::Juggernaut,
                behavior: domain::models::AlienBehavior::Chasing,
                orbit_direction: 1.0,
                heading: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: 30.0,
                is_targetable: true,
            },
            Position2D(pos),
            Health {
                current: hp,
                max: hp,
            },
            Shield {
                current: shield,
                max: shield,
            },
        ))
        .id()
}

fn player_pos_and_reset_cooldowns(app: &mut App) -> Vec2 {
    let mut q = app
        .world_mut()
        .query_filtered::<(&Position2D, &mut FireCooldown, &mut AbilityCooldowns), With<Player>>();
    let (pos, mut fire_cd, mut ab_cd) = q.single_mut(app.world_mut()).unwrap();
    fire_cd.0 = 0.0;
    ab_cd.emp_remaining = 0.0;
    ab_cd.rocket_remaining = 0.0;
    pos.0
}

#[test]
fn elemental_ammo_requires_direct_player_non_plasma_hit() {
    let mut app = build_headless_sim_app(0x5157_0001);
    player_pos_and_reset_cooldowns(&mut app);

    // Place a shielded alien directly to the right of the player, outside safe zone?
    // Move player & alien to open space (e.g. 2000, 2000) so combat isn't safe-zone blocked.
    let arena_pos = Vec2::new(2_000.0, 2_000.0);
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = arena_pos;
    }
    let alien_pos = arena_pos + Vec2::new(150.0, 0.0);
    let alien = spawn_test_alien(&mut app, alien_pos, 50_000.0, 5_000.0);

    // 1. EMP uses LaserAmmoType::Arc internally for AlienHitMessage; must NOT complete ElementalAmmo.
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.emp_pressed = true;
    }
    step_ticks(&mut app, 2);
    assert!(
        !app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::ElementalAmmo)
            .completed,
        "EMP must not complete ElementalAmmo"
    );

    // 2. Direct hit with default Plasma (X1) must NOT complete ElementalAmmo.
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.selected_ammo = LaserAmmoType::Plasma;
        input.aim_world_pos = alien_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 15);
    {
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    }
    assert!(
        !app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::ElementalAmmo)
            .completed,
        "Default Plasma ammo must not complete ElementalAmmo"
    );

    // 3. Direct hit with Cryo (X2) MUST complete ElementalAmmo and enqueue toast once.
    let _ = player_pos_and_reset_cooldowns(&mut app);
    {
        let mut input = app.world_mut().resource_mut::<PlayerInput>();
        input.selected_ammo = LaserAmmoType::Cryo;
        input.aim_world_pos = alien_pos;
        input.fire_primary = true;
    }
    step_ticks(&mut app, 15);
    {
        app.world_mut().resource_mut::<PlayerInput>().fire_primary = false;
    }
    assert!(
        app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::ElementalAmmo)
            .completed
    );
    assert!(
        app.world()
            .resource::<PendingQuestToasts>()
            .queue
            .contains(&QuestId::ElementalAmmo)
    );
    let _ = alien;
}

#[test]
fn emp_shockwave_requires_stripping_hostile_shield() {
    let mut app = build_headless_sim_app(0x5157_0002);
    let arena_pos = Vec2::new(2_000.0, 2_000.0);
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).unwrap().0 = arena_pos;
    }

    // Spawn an unshielded alien nearby + fire EMP: must NOT complete EmpShockwave.
    spawn_test_alien(&mut app, arena_pos + Vec2::new(120.0, 0.0), 10_000.0, 0.0);
    let _ = player_pos_and_reset_cooldowns(&mut app);
    app.world_mut().resource_mut::<PlayerInput>().emp_pressed = true;
    step_ticks(&mut app, 2);
    assert!(
        !app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::EmpShockwave)
            .completed,
        "EMP against zero-shield hostiles must not complete EmpShockwave"
    );

    // Spawn a shielded alien within EMP radius and trigger EMP: MUST complete EmpShockwave.
    spawn_test_alien(
        &mut app,
        arena_pos + Vec2::new(140.0, 0.0),
        10_000.0,
        2_000.0,
    );
    let _ = player_pos_and_reset_cooldowns(&mut app);
    app.world_mut().resource_mut::<PlayerInput>().emp_pressed = true;
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::EmpShockwave)
            .completed
    );
}

#[test]
fn combat_modes_requires_both_emitter_and_modulator() {
    let mut app = build_headless_sim_app(0x5157_0003);
    {
        app.world_mut().resource_mut::<PlayerProgression>().credits = 1_000_000;
    }

    // Purchase & activate a non-default Weapon Emitter (Flak).
    app.world_mut().write_message(PurchaseWeaponEmitterMessage {
        emitter: WeaponEmitterId::Flak,
    });
    step_ticks(&mut app, 2);

    let state = app.world().resource::<QuestState>();
    let entry = state.data.entry(QuestId::CombatModes);
    assert_eq!(entry.sub_steps_mask, 0b01);
    assert!(!entry.completed);

    // Also verify default modulator is still active.
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_shield_modulator,
        ShieldModulatorId::Deflector
    );

    // Purchase & activate a non-default Shield Modulator (Reactive) to complete both steps.
    app.world_mut()
        .write_message(PurchaseShieldModulatorMessage {
            modulator: ShieldModulatorId::Reactive,
        });
    step_ticks(&mut app, 2);

    let state = app.world().resource::<QuestState>();
    let entry = state.data.entry(QuestId::CombatModes);
    assert_eq!(entry.sub_steps_mask, 0b11);
    assert!(entry.completed);
    assert_eq!(
        app.world()
            .resource::<PlayerLoadout>()
            .active_shield_modulator,
        ShieldModulatorId::Reactive
    );
}

#[test]
fn fleet_command_ignores_stance_toggle_and_requires_tactical_plus_rts_order() {
    let mut app = build_headless_sim_app(0x5157_0004);
    app.world_mut().resource_mut::<PlayerProgression>().credits = 100_000;
    app.world_mut().resource_mut::<PlayerProgression>().scrap = 1_000;

    // Recruit a wingman (completes FirstWingman).
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::FirstWingman)
            .completed
    );

    // Switching stance (Z/X/V) MUST NOT mark issued_rts_order.
    app.world_mut().write_message(SetFleetStanceMessage {
        stance: FleetStance::Hold,
    });
    app.world_mut().write_message(SetFleetStanceMessage {
        stance: FleetStance::Engage,
    });
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::FleetCommand)
            .sub_steps_mask,
        0
    );

    // Open Tactical View (sub-step 0) + issue RTS MoveTo (sub-step 1).
    app.world_mut()
        .write_message(UiMilestoneMessage(UiMilestoneKind::TacticalViewOpened));
    app.world_mut().write_message(IssueFleetOrderMessage {
        unit_ids: vec![],
        order_kind: FleetOrderCommand::MoveTo(Vec2::new(1_000.0, 1_000.0)),
    });
    step_ticks(&mut app, 2);

    let entry = app
        .world()
        .resource::<QuestState>()
        .data
        .entry(QuestId::FleetCommand);
    assert!(entry.completed);
    assert!(!entry.claimed);
}

#[test]
fn stance_order_applies_attack_move_without_completing_rts_quest_step() {
    let mut app = build_headless_sim_app(0x5157_0007);
    app.world_mut().resource_mut::<PlayerProgression>().credits = 100_000;
    app.world_mut().resource_mut::<PlayerProgression>().scrap = 1_000;

    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);

    app.world_mut().write_message(IssueStanceOrderMessage {
        order_kind: FleetOrderCommand::AttackMove(Vec2::new(900.0, 900.0)),
    });
    step_ticks(&mut app, 1);

    {
        let entry = app
            .world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::FleetCommand);
        assert_eq!(
            entry.sub_steps_mask & 0b10,
            0,
            "non-RTS stance order must not mark the RTS order sub-step"
        );
    }

    let mut fleet_q = app.world_mut().query::<&FleetUnit>();
    let unit = fleet_q
        .iter(app.world())
        .next()
        .expect("wingman must exist");
    assert!(
        matches!(unit.order, FleetOrder::AttackMove(_)),
        "stance order must apply AttackMove to the Flagship Wing"
    );
}

#[test]
fn defense_gate_turret_placement_marks_galaxy_defense_gate_step_one() {
    let mut app = build_headless_sim_app(0x5157_0008);
    warp_to_sector(&mut app, SectorId::DefenseGate);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 50_000;
        prog.scrap = 500;
    }

    let turret_pos = Vec2::new(WARP_CORE_POSITION.x + 200.0, WARP_CORE_POSITION.y);
    app.world_mut().write_message(PlaceTurretMessage {
        kind: TurretKind::FlakBattery,
        position: turret_pos,
    });
    step_ticks(&mut app, 2);

    let mask = app
        .world()
        .resource::<QuestState>()
        .data
        .entry(QuestId::GalaxyDefenseGate)
        .sub_steps_mask;
    assert_eq!(
        mask & 0b10,
        0b10,
        "Defense Gate turret placement must mark GalaxyDefenseGate sub-step 1"
    );
    let turret_count = {
        let mut turret_q = app.world_mut().query::<&DefenseTurret>();
        turret_q.iter(app.world()).count()
    };
    assert_eq!(turret_count, 1, "turret must be placed in Defense Gate");
}

#[test]
fn offscreen_ore_delivery_marks_first_mining_hub_step_one() {
    let mut app = build_headless_sim_app(0x5157_0009);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 100_000;
        prog.scrap = 200;
        prog.ore = 0;
    }

    warp_to_sector(&mut app, SectorId::AmberBelt);
    let asteroid = sector_asteroid_nodes(SectorId::AmberBelt)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 150.0, asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);
    {
        let entry = app
            .world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::FirstMiningHub);
        assert_eq!(entry.sub_steps_mask & 0b01, 0b01);
        assert_eq!(entry.sub_steps_mask & 0b10, 0);
    }

    warp_to_sector(&mut app, SectorId::FrontierBay);
    let mut saw_offscreen_deposit = false;
    for _ in 0..360 {
        app.update();
        {
            let msgs = app
                .world()
                .resource::<Messages<OffscreenOreDepositedMessage>>();
            let mut cursor = msgs.get_cursor();
            if cursor
                .read(msgs)
                .any(|m| m.sector == SectorId::AmberBelt && m.amount > 0)
            {
                saw_offscreen_deposit = true;
            }
        }
        if saw_offscreen_deposit
            && app
                .world()
                .resource::<QuestState>()
                .data
                .entry(QuestId::FirstMiningHub)
                .completed
        {
            break;
        }
    }

    assert!(
        saw_offscreen_deposit,
        "off-screen MiningHub catch-up must emit OffscreenOreDepositedMessage"
    );
    let mask = app
        .world()
        .resource::<QuestState>()
        .data
        .entry(QuestId::FirstMiningHub)
        .sub_steps_mask;
    assert_eq!(
        mask, 0b11,
        "OffscreenOreDepositedMessage must mark FirstMiningHub sub-step 1"
    );
    assert!(app.world().resource::<PlayerProgression>().ore > 0);
}

#[test]
fn out_of_order_completion_claim_all_and_pin_auto_advance() {
    let mut app = build_headless_sim_app(0x5157_0005);

    // Pin Quest 1 (FlightCheck).
    app.world_mut()
        .write_message(PinQuestMessage(Some(QuestId::FlightCheck)));
    step_ticks(&mut app, 1);

    // Complete Quest 1, Quest 2 (via OutfittingAndGrid? Use Jump Gate to AmberBelt for Quest 10,
    // EmpireDashboardOpened for Quest 13, SectorLiberatedMessage for Quest 15, and complete Quest 2).
    warp_to_sector(&mut app, SectorId::AmberBelt);
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::IntoAmberBelt)
            .completed
    );

    app.world_mut()
        .write_message(UiMilestoneMessage(UiMilestoneKind::EmpireDashboardOpened));
    app.world_mut().write_message(SectorLiberatedMessage {
        sector: SectorId::AmberBelt,
        boss_profile: domain::boss::BossProfileId::AmberOverseer,
        is_first_liberation: true,
        is_replay: false,
        credits: 0,
        scrap: 0,
        ore: 0,
    });
    {
        let mut qs = app.world_mut().resource_mut::<QuestState>();
        qs.data.complete_quest(QuestId::FlightCheck);
        qs.data.complete_quest(QuestId::OutfittingAndGrid);
    }
    step_ticks(&mut app, 1);

    // Claiming pinned Quest 1 must skip Ready-to-Claim Quest 2 and advance pin to Quest 3 (ElementalAmmo).
    app.world_mut()
        .write_message(ClaimQuestMessage(QuestId::FlightCheck));
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<QuestState>().data.pinned_quest,
        Some(QuestId::ElementalAmmo)
    );

    let credits_before_all = app.world().resource::<PlayerProgression>().credits;
    let expected_sum = quest_definition(QuestId::OutfittingAndGrid).reward.credits
        + quest_definition(QuestId::IntoAmberBelt).reward.credits
        + quest_definition(QuestId::EmpireCommand).reward.credits
        + quest_definition(QuestId::SectorLiberation).reward.credits;

    // ClaimAllQuestsMessage claims all remaining ready quests across pages 1-3.
    app.world_mut().write_message(ClaimAllQuestsMessage);
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before_all + expected_sum
    );
    assert_eq!(
        app.world()
            .resource::<QuestState>()
            .data
            .ready_to_claim_count(),
        0
    );

    // Sending ClaimAllQuestsMessage again must NOT double-pay.
    app.world_mut().write_message(ClaimAllQuestsMessage);
    step_ticks(&mut app, 1);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before_all + expected_sum
    );
}

#[test]
fn save_load_preserves_quests_and_hints_while_reset_clears_appropriately() {
    let mut app = build_headless_sim_app(0x5157_0006);

    app.world_mut()
        .write_message(MarkHintSeenMessage(ContextualHintId::Shop));
    app.world_mut()
        .write_message(PinQuestMessage(Some(QuestId::OutfittingAndGrid)));
    app.world_mut()
        .write_message(UiMilestoneMessage(UiMilestoneKind::EmpireDashboardOpened));
    step_ticks(&mut app, 2);

    let snap = extract_save_data_from_world(app.world_mut()).expect("save snapshot");
    let raw = encode_save(&snap, 1_750_000_100).expect("encode");
    let decoded = decode_and_validate_save(&raw).expect("decode");

    // ResetHintsMessage clears seen_hints while keeping quest progress intact.
    app.world_mut().write_message(ResetHintsMessage);
    step_ticks(&mut app, 1);
    assert!(
        app.world()
            .resource::<QuestState>()
            .data
            .seen_hints
            .is_empty()
    );
    assert!(
        app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::EmpireCommand)
            .completed
    );

    // ResetProgressMessage wipes quests, seen_hints, and PendingQuestToasts.
    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 1);
    assert!(
        !app.world()
            .resource::<QuestState>()
            .data
            .entry(QuestId::EmpireCommand)
            .completed
    );
    assert_eq!(app.world().resource::<QuestState>().data.pinned_quest, None);
    assert!(
        app.world()
            .resource::<PendingQuestToasts>()
            .queue
            .is_empty()
    );

    // LoadSaveDataMessage restores QuestState and seen_hints without spamming toasts.
    app.world_mut()
        .write_message(LoadSaveDataMessage { data: decoded });
    step_ticks(&mut app, 1);
    let restored = &app.world().resource::<QuestState>().data;
    assert_eq!(restored.pinned_quest, Some(QuestId::OutfittingAndGrid));
    assert!(restored.entry(QuestId::EmpireCommand).completed);
    assert_eq!(restored.seen_hints, vec![ContextualHintId::Shop]);
    assert!(
        app.world()
            .resource::<PendingQuestToasts>()
            .queue
            .is_empty()
    );
}
