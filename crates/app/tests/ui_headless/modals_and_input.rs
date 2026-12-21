//! Test Groups A & C: Exhaustive `ActiveModal` lifecycle, mandatory-choice guards,
//! first-boot preset flow, hotkey routing, and `BlocksWorldInput` click suppression.

use app::input::ControlMode;
use app::settings::AppSettings;
use app::ui::{
    ActiveModal, BlocksWorldInput, ModalRoot, UiAction, UiButton, UiState, ui_blocks_world_input,
};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use domain::settings::{BloomPreset, DisplaySettings, GraphicsPreset};
use sim::{
    DefenseGateVictoryMessage, DefensePhase, DefenseWaveState, PlayerInput, SimPaused,
    SimTickCounter,
};

use super::harness::HeadlessClientHarness;

const ALL_ACTIVE_MODALS: [ActiveModal; 8] = [
    ActiveModal::None,
    ActiveModal::Shop,
    ActiveModal::Hangar,
    ActiveModal::Settings,
    ActiveModal::Empire,
    ActiveModal::Quests,
    ActiveModal::DefenseVictory,
    ActiveModal::GraphicsFirstBoot,
];

/// Exhaustive compile-time guard over every `ActiveModal` variant (ZERO `_` wildcard!).
/// Adding a new `ActiveModal` variant will fail to compile until its modal test spec is added here.
fn active_modal_is_mandatory_spec(modal: ActiveModal) -> bool {
    match modal {
        ActiveModal::None
        | ActiveModal::Shop
        | ActiveModal::Hangar
        | ActiveModal::Settings
        | ActiveModal::Empire
        | ActiveModal::Quests => false,
        ActiveModal::DefenseVictory | ActiveModal::GraphicsFirstBoot => true,
    }
}

fn prepare_modal(h: &mut HeadlessClientHarness, modal: ActiveModal) {
    if modal == ActiveModal::DefenseVictory {
        {
            let mut def = h.app.world_mut().resource_mut::<DefenseWaveState>();
            def.phase = DefensePhase::Victory;
        }
        h.app
            .world_mut()
            .resource_mut::<UiState>()
            .defense_victory_summary = Some(DefenseGateVictoryMessage {
            first_time_mastery: true,
            total_clears: 1,
            core_hp_ratio: 0.92,
            credits: 120_000,
            scrap: 240,
            ore: 500,
            rockets: 30,
        });
    } else {
        h.app.world_mut().resource_mut::<DefenseWaveState>().phase = DefensePhase::Inactive;
        h.app
            .world_mut()
            .resource_mut::<UiState>()
            .defense_victory_summary = None;
    }
    {
        let mut ui = h.app.world_mut().resource_mut::<UiState>();
        ui.active_modal = modal;
        ui.modal_dirty = true;
    }
    h.step(2);
}

fn modal_root_count(app: &mut App) -> usize {
    let mut q = app.world_mut().query_filtered::<Entity, With<ModalRoot>>();
    q.iter(app.world()).count()
}

#[test]
fn all_active_modals_lifecycle_pause_and_mandatory_guards() {
    let mut h = HeadlessClientHarness::build("modals_lifecycle");

    for modal in ALL_ACTIVE_MODALS {
        let expected_mandatory = active_modal_is_mandatory_spec(modal);
        assert_eq!(
            modal.is_mandatory_choice(),
            expected_mandatory,
            "{modal:?} mandatory-choice contract mismatch"
        );

        prepare_modal(&mut h, modal);

        if modal == ActiveModal::None {
            assert_eq!(modal_root_count(&mut h.app), 0);
            assert!(!h.app.world().resource::<SimPaused>().0);
            continue;
        }

        assert_eq!(
            modal_root_count(&mut h.app),
            1,
            "{modal:?} must spawn exactly one ModalRoot"
        );
        assert!(
            h.app.world().resource::<SimPaused>().0,
            "{modal:?} must pause simulation"
        );

        if expected_mandatory {
            for blocked_key in [
                KeyCode::Escape,
                KeyCode::KeyB,
                KeyCode::KeyI,
                KeyCode::KeyO,
                KeyCode::KeyM,
                KeyCode::KeyL,
            ] {
                h.tap_key(blocked_key);
                assert_eq!(
                    h.app.world().resource::<UiState>().active_modal,
                    modal,
                    "mandatory modal {modal:?} must ignore hotkey {blocked_key:?}"
                );
                assert!(h.app.world().resource::<SimPaused>().0);
            }

            // Clicking non-whitelisted UI actions must also be rejected while mandatory modal is open.
            h.click_action(UiAction::CloseModal);
            h.click_action(UiAction::OpenShop);
            h.step(1);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                modal,
                "mandatory modal {modal:?} must block CloseModal/OpenShop clicks"
            );
        } else {
            h.tap_key(KeyCode::Escape);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::None,
                "non-mandatory modal {modal:?} must close on Escape"
            );
            assert_eq!(
                modal_root_count(&mut h.app),
                0,
                "closing {modal:?} must despawn ModalRoot"
            );
            assert!(
                !h.app.world().resource::<SimPaused>().0,
                "closing {modal:?} must resume simulation"
            );
        }
    }
}

#[test]
fn first_boot_graphics_modal_holds_pause_until_preset_chosen() {
    let settings = DisplaySettings {
        graphics_preset_chosen: false,
        ..DisplaySettings::default()
    };
    let mut h = HeadlessClientHarness::build_with_settings("first_boot", settings);
    // Run one extra frame so rebuild_modal_if_dirty spawns the first-boot ModalRoot.
    h.step(1);

    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::GraphicsFirstBoot
    );
    assert!(h.app.world().resource::<SimPaused>().0);
    assert_eq!(modal_root_count(&mut h.app), 1);

    let ticks_while_paused = h.app.world().resource::<SimTickCounter>().ticks;
    h.step(5);
    assert_eq!(
        h.app.world().resource::<SimTickCounter>().ticks,
        ticks_while_paused,
        "simulation must stay frozen while GraphicsFirstBoot is open"
    );

    // Find the real spawned Balanced preset button inside the modal and click it.
    let balanced_btn = {
        let mut q = h
            .app
            .world_mut()
            .query_filtered::<(Entity, &UiAction), With<UiButton>>();
        q.iter(h.app.world())
            .find_map(|(e, a)| {
                matches!(
                    a,
                    UiAction::ChooseFirstBootGraphicsPreset(GraphicsPreset::Balanced)
                )
                .then_some(e)
            })
            .expect("GraphicsFirstBoot modal must spawn Balanced preset button")
    };
    h.click_entity(balanced_btn);
    h.step(3);

    let app_settings = &h.app.world().resource::<AppSettings>().0;
    assert!(app_settings.graphics_preset_chosen);
    assert_eq!(app_settings.bloom_preset, BloomPreset::Normal);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::None
    );
    assert!(!h.app.world().resource::<SimPaused>().0);
    assert_eq!(modal_root_count(&mut h.app), 0);
    assert!(
        h.app.world().resource::<SimTickCounter>().ticks > ticks_while_paused,
        "choosing first-boot preset must resume FixedUpdate ticks"
    );
}

#[test]
fn modal_hud_and_control_mode_hotkeys_route_cleanly() {
    let mut h = HeadlessClientHarness::build("hotkeys");

    let modal_keys = [
        (KeyCode::KeyB, ActiveModal::Shop),
        (KeyCode::KeyI, ActiveModal::Hangar),
        (KeyCode::KeyO, ActiveModal::Settings),
        (KeyCode::F10, ActiveModal::Settings),
        (KeyCode::KeyM, ActiveModal::Empire),
        (KeyCode::F2, ActiveModal::Empire),
        (KeyCode::KeyL, ActiveModal::Quests),
    ];

    for (key, expected_modal) in modal_keys {
        h.tap_key(key);
        assert_eq!(
            h.app.world().resource::<UiState>().active_modal,
            expected_modal,
            "{key:?} must open {expected_modal:?}"
        );
        // Pressing the same key again toggles it closed.
        h.tap_key(key);
        assert_eq!(
            h.app.world().resource::<UiState>().active_modal,
            ActiveModal::None,
            "second {key:?} press must close {expected_modal:?}"
        );
    }

    // Backquote toggles Dev Bar without pausing simulation.
    assert!(!h.app.world().resource::<UiState>().show_dev_bar);
    h.tap_key(KeyCode::Backquote);
    assert!(h.app.world().resource::<UiState>().show_dev_bar);
    h.tap_key(KeyCode::Backquote);
    assert!(!h.app.world().resource::<UiState>().show_dev_bar);

    // Tab toggles Pilot <-> TacticalCommand.
    assert_eq!(*h.app.world().resource::<ControlMode>(), ControlMode::Pilot);
    h.tap_key(KeyCode::Tab);
    assert_eq!(
        *h.app.world().resource::<ControlMode>(),
        ControlMode::TacticalCommand
    );
    h.tap_key(KeyCode::Tab);
    assert_eq!(*h.app.world().resource::<ControlMode>(), ControlMode::Pilot);
}

#[test]
fn blocks_world_input_suppresses_primary_fire_on_modal_and_hovered_hud_panel() {
    let mut h = HeadlessClientHarness::build("blocks_world_input");

    // Hold LMB in open Pilot mode with no HUD panel hovered -> fire_primary == true.
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    h.step(1);
    assert!(
        h.app.world().resource::<PlayerInput>().fire_primary,
        "LMB should fire when no modal is open and no UI panel is hovered"
    );

    // Hover a real spawned BlocksWorldInput HUD panel -> ui_blocks_world_input == true & fire suppressed.
    let panel_entity = {
        let mut q = h
            .app
            .world_mut()
            .query_filtered::<Entity, (With<BlocksWorldInput>, With<Hovered>)>();
        q.iter(h.app.world())
            .next()
            .expect("HUD must spawn BlocksWorldInput panels with Hovered")
    };
    h.app
        .world_mut()
        .entity_mut(panel_entity)
        .insert(Hovered(true));
    h.step(1);

    let blocked_now = {
        let mut state =
            bevy::ecs::system::SystemState::<(Res<UiState>, app::ui::UiBlockQuery)>::new(
                h.app.world_mut(),
            );
        let (ui_state, hovered_q) = state.get(h.app.world()).expect("UiBlockQuery state");
        ui_blocks_world_input(&ui_state, &hovered_q)
    };
    assert!(
        blocked_now,
        "hovered BlocksWorldInput panel must report ui_blocks_world_input == true"
    );
    assert!(
        !h.app.world().resource::<PlayerInput>().fire_primary,
        "hovered BlocksWorldInput panel must suppress primary fire"
    );

    // Clear hover, open Shop modal -> modal alone must still suppress primary fire.
    h.app
        .world_mut()
        .entity_mut(panel_entity)
        .insert(Hovered(false));
    prepare_modal(&mut h, ActiveModal::Shop);
    assert!(
        !h.app.world().resource::<PlayerInput>().fire_primary,
        "open modal must suppress primary fire even with no panel hovered"
    );
}
