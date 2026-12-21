//! Full-loop headless client E2E flows covering Shop/Hangar/Save/Reset/Import,
//! Tactical RTS control groups & placement cancellation, and Graphics preset overrides/reset.

use std::fs;
use std::path::Path;

use app::input::{ControlMode, FleetSelection};
use app::save_io::SaveRuntimeState;
use app::settings::AppSettings;
use app::ui::{
    ActiveModal, HudAlertFeed, MinimapPanState, SettingsTab, ShopTab, UiAction, UiButton, UiState,
};
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::item_catalog;
use domain::defense::TurretKind;
use domain::fleet::FleetUnitKind;
use domain::industry::StructureKind;
use domain::sector::SectorId;
use domain::settings::{BloomPreset, DisplaySettings, GraphicsPreset};
use sim::{
    ActiveSector, FleetUnit, Health, JumpGate, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D,
};

use super::harness::HeadlessClientHarness;

fn find_spawned_button(
    app: &mut App,
    label: &str,
    matches_action: impl Fn(&UiAction) -> bool,
) -> Entity {
    let mut q = app
        .world_mut()
        .query_filtered::<(Entity, &UiAction), With<UiButton>>();
    q.iter(app.world())
        .find_map(|(entity, action)| matches_action(action).then_some(entity))
        .unwrap_or_else(|| panic!("expected spawned UiButton for {label}"))
}

fn dir_entries_sorted(path: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

#[test]
fn e2e_shop_buy_hangar_equip_save_reset_and_import_restore() {
    let repo_saves_before = dir_entries_sorted(Path::new("saves"));
    let settings_mtime_before = fs::metadata("spacegame_settings.json")
        .ok()
        .and_then(|m| m.modified().ok());

    let mut h = HeadlessClientHarness::build("e2e_shop_hangar_save_restore");
    let starting_credits = 50_000_u32;
    let starting_scrap = 120_u32;
    let las2_price = item_catalog()
        .into_iter()
        .find(|item| item.id == "las_2")
        .expect("las_2 exists in item catalog")
        .price;

    {
        let mut prog = h.app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = starting_credits;
        prog.scrap = starting_scrap;
    }

    // 1. Open Shop via real KeyB hotkey and buy `las_2` by clicking the real spawned button.
    h.tap_key(KeyCode::KeyB);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::Shop
    );

    let buy_las2_btn = find_spawned_button(
        &mut h.app,
        "BuyItem(las_2)",
        |action| matches!(action, UiAction::BuyItem(id) if id == "las_2"),
    );
    h.click_entity(buy_las2_btn);
    h.step(2);

    let expected_credits = starting_credits - las2_price;
    assert_eq!(
        h.app.world().resource::<PlayerProgression>().credits,
        expected_credits
    );
    assert!(
        h.app.world().resource::<PlayerLoadout>().owns_item("las_2"),
        "clicking BuyItem(las_2) must add las_2 to PlayerLoadout"
    );

    // 2. Switch to Hangar via KeyI and exercise real spawned ToggleEquip("las_2") button.
    // Buying in safe zone auto-equips when slots/MW allow, so toggle unequip -> equip to verify both.
    h.tap_key(KeyCode::KeyI);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::Hangar
    );

    if h.app
        .world()
        .resource::<PlayerLoadout>()
        .is_equipped("las_2")
    {
        let unequip_btn = find_spawned_button(
            &mut h.app,
            "ToggleEquip(las_2) unequip",
            |action| matches!(action, UiAction::ToggleEquip(id) if id == "las_2"),
        );
        h.click_entity(unequip_btn);
        h.step(2);
        assert!(
            !h.app
                .world()
                .resource::<PlayerLoadout>()
                .is_equipped("las_2"),
            "first ToggleEquip click must unequip auto-equipped las_2"
        );
    }

    let equip_btn = find_spawned_button(
        &mut h.app,
        "ToggleEquip(las_2) equip",
        |action| matches!(action, UiAction::ToggleEquip(id) if id == "las_2"),
    );
    h.click_entity(equip_btn);
    h.step(2);
    assert!(
        h.app
            .world()
            .resource::<PlayerLoadout>()
            .is_equipped("las_2"),
        "clicking ToggleEquip(las_2) in Hangar must equip las_2"
    );

    // 3. Open Settings -> SaveData and trigger real SaveNow + ExportSave buttons.
    h.tap_key(KeyCode::KeyO);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::Settings
    );

    let save_tab_btn = find_spawned_button(&mut h.app, "SelectSettingsTab(SaveData)", |action| {
        matches!(action, UiAction::SelectSettingsTab(SettingsTab::SaveData))
    });
    h.click_entity(save_tab_btn);
    h.step(2);

    let save_now_btn = find_spawned_button(&mut h.app, "SaveNow", |action| {
        matches!(action, UiAction::SaveNow)
    });
    h.click_entity(save_now_btn);
    h.step(2);

    let export_btn = find_spawned_button(&mut h.app, "ExportSave", |action| {
        matches!(action, UiAction::ExportSave)
    });
    h.click_entity(export_btn);
    h.step(2);

    let temp_files = dir_entries_sorted(h.temp_dir.path());
    assert!(
        temp_files.iter().any(|name| name == "autosave.json"),
        "SaveNow must write autosave.json inside temp_dir, got {temp_files:?}"
    );
    let exported_filename = temp_files
        .iter()
        .find(|name| name.starts_with("export_") && name.ends_with(".json"))
        .cloned()
        .unwrap_or_else(|| {
            panic!("ExportSave must write export_*.json inside temp_dir, got {temp_files:?}")
        });

    // 4. Double-click ResetProgressClick and verify full sim + transient client reset.
    let reset_arm_btn = find_spawned_button(&mut h.app, "ResetProgressClick (arm)", |action| {
        matches!(action, UiAction::ResetProgressClick)
    });
    h.click_entity(reset_arm_btn);
    h.step(2);
    assert!(
        h.app
            .world()
            .resource::<SaveRuntimeState>()
            .reset_confirm_armed,
        "first ResetProgressClick must arm reset confirmation"
    );

    let reset_confirm_btn =
        find_spawned_button(&mut h.app, "ResetProgressClick (confirm)", |action| {
            matches!(action, UiAction::ResetProgressClick)
        });
    h.click_entity(reset_confirm_btn);
    h.step(3);

    assert_eq!(h.app.world().resource::<PlayerProgression>().credits, 0);
    assert!(!h.app.world().resource::<PlayerLoadout>().owns_item("las_2"));
    assert!(
        !h.app
            .world()
            .resource::<PlayerLoadout>()
            .is_equipped("las_2")
    );
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::None
    );
    assert!(
        h.app
            .world()
            .resource::<FleetSelection>()
            .selected_unit_ids
            .is_empty()
    );
    assert!(h.app.world().resource::<HudAlertFeed>().is_empty());
    assert_eq!(*h.app.world().resource::<ControlMode>(), ControlMode::Pilot);
    assert!(!h.app.world().resource::<MinimapPanState>().blocks_world());

    // 5. Re-open Settings -> SaveData and click the real ImportSaveFile(exported_filename) button.
    h.tap_key(KeyCode::KeyO);
    let save_tab_btn = find_spawned_button(&mut h.app, "SelectSettingsTab(SaveData)", |action| {
        matches!(action, UiAction::SelectSettingsTab(SettingsTab::SaveData))
    });
    h.click_entity(save_tab_btn);
    h.step(2);

    let import_btn = find_spawned_button(
        &mut h.app,
        "ImportSaveFile",
        |action| matches!(action, UiAction::ImportSaveFile(name) if name == &exported_filename),
    );
    h.click_entity(import_btn);
    h.step(3);

    assert_eq!(
        h.app.world().resource::<PlayerProgression>().credits,
        expected_credits
    );
    assert_eq!(
        h.app.world().resource::<PlayerProgression>().scrap,
        starting_scrap
    );
    assert!(
        h.app.world().resource::<PlayerLoadout>().owns_item("las_2"),
        "importing exported save must restore las_2 ownership"
    );
    assert!(
        h.app
            .world()
            .resource::<PlayerLoadout>()
            .is_equipped("las_2"),
        "importing exported save must restore las_2 equipped state"
    );
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::None
    );

    // Ensure zero pollution in repo-root saves/ or spacegame_settings.json.
    assert_eq!(repo_saves_before, dir_entries_sorted(Path::new("saves")));
    let settings_mtime_after = fs::metadata("spacegame_settings.json")
        .ok()
        .and_then(|m| m.modified().ok());
    assert_eq!(settings_mtime_before, settings_mtime_after);
}

#[test]
fn e2e_tactical_control_groups_and_placement_cancel() {
    let mut h = HeadlessClientHarness::build("e2e_tactical_groups_cancel");
    {
        let mut prog = h.app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
        prog.ore = 600;
    }

    // 1. Recruit 2 live FleetUnits through the real Shop -> Fleet UI buttons.
    h.tap_key(KeyCode::KeyB);
    let fleet_tab_btn = find_spawned_button(&mut h.app, "SelectShopTab(Fleet)", |action| {
        matches!(action, UiAction::SelectShopTab(ShopTab::Fleet))
    });
    h.click_entity(fleet_tab_btn);
    h.step(2);

    for _ in 0..2 {
        let recruit_btn = find_spawned_button(
            &mut h.app,
            "RecruitFleetUnit(VanguardInterceptor)",
            |action| {
                matches!(
                    action,
                    UiAction::RecruitFleetUnit(FleetUnitKind::VanguardInterceptor)
                )
            },
        );
        h.click_entity(recruit_btn);
        h.step(2);
    }

    h.tap_key(KeyCode::Escape);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::None
    );

    let (expected_ids, drag_start, drag_end) = {
        let mut q = h
            .app
            .world_mut()
            .query::<(&FleetUnit, &Position2D, &Health)>();
        let mut ids = Vec::new();
        let mut min_p = Vec2::splat(f32::MAX);
        let mut max_p = Vec2::splat(f32::MIN);
        for (unit, pos, hp) in q.iter(h.app.world()) {
            if !is_destroyed(hp.current) {
                ids.push(unit.id);
                min_p = min_p.min(pos.0);
                max_p = max_p.max(pos.0);
            }
        }
        ids.sort_unstable();
        (ids, min_p - Vec2::splat(60.0), max_p + Vec2::splat(60.0))
    };
    assert_eq!(
        expected_ids.len(),
        2,
        "must recruit exactly 2 live FleetUnits"
    );

    // 2. Press Tab to enter TacticalCommand and marquee-select both live units.
    h.tap_key(KeyCode::Tab);
    assert_eq!(
        *h.app.world().resource::<ControlMode>(),
        ControlMode::TacticalCommand
    );

    h.app
        .world_mut()
        .resource_mut::<PlayerInput>()
        .aim_world_pos = drag_start;
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    h.app.update();

    h.app
        .world_mut()
        .resource_mut::<PlayerInput>()
        .aim_world_pos = drag_end;
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear_just_pressed(MouseButton::Left);
    h.app.update();

    h.app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    h.app.update();
    h.app
        .world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .clear();
    h.app.update();

    let mut selected = h
        .app
        .world()
        .resource::<FleetSelection>()
        .selected_unit_ids
        .clone();
    selected.sort_unstable();
    assert_eq!(
        selected, expected_ids,
        "marquee drag must select both live FleetUnits"
    );

    // 3. Bind Control Group 1 (Ctrl + Digit1), clear selection, and recall with Digit1.
    {
        let mut keys = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::Digit1);
    }
    h.app.update();
    {
        let mut keys = h.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::Digit1);
        keys.release(KeyCode::ControlLeft);
        keys.clear();
    }
    h.app.update();

    h.app
        .world_mut()
        .resource_mut::<FleetSelection>()
        .clear_selected();
    assert!(
        h.app
            .world()
            .resource::<FleetSelection>()
            .selected_unit_ids
            .is_empty()
    );

    h.tap_key(KeyCode::Digit1);
    let mut recalled = h
        .app
        .world()
        .resource::<FleetSelection>()
        .selected_unit_ids
        .clone();
    recalled.sort_unstable();
    assert_eq!(
        recalled, expected_ids,
        "Digit1 must restore exact FleetSelection bound to Control Group 1"
    );

    // 4. Arm Outpost placement (MiningHub) in FrontierBay and cancel via real Escape input.
    let outpost_btn = find_spawned_button(&mut h.app, "ArmOutpostPlacement(MiningHub)", |action| {
        matches!(
            action,
            UiAction::ArmOutpostPlacement(StructureKind::MiningHub)
        )
    });
    h.click_entity(outpost_btn);
    h.step(1);
    assert_eq!(
        h.app
            .world()
            .resource::<FleetSelection>()
            .pending_outpost_structure,
        Some(StructureKind::MiningHub)
    );

    h.tap_key(KeyCode::Escape);
    assert!(
        h.app
            .world()
            .resource::<FleetSelection>()
            .pending_outpost_structure
            .is_none(),
        "Escape must cancel pending outpost placement"
    );
    let input_after_outpost_cancel = *h.app.world().resource::<PlayerInput>();
    assert!(!input_after_outpost_cancel.fire_primary);
    assert!(!input_after_outpost_cancel.launch_rockets_pressed);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::None
    );

    // 5. Warp into DefenseGate via the real FrontierBay JumpGate (KeyJ in Pilot mode),
    // re-enter TacticalCommand, arm FlakBattery turret placement, and cancel via real RMB input.
    h.tap_key(KeyCode::Tab);
    assert_eq!(*h.app.world().resource::<ControlMode>(), ControlMode::Pilot);

    let defense_gate_pos = {
        let mut q = h.app.world_mut().query::<(&Position2D, &JumpGate)>();
        q.iter(h.app.world())
            .find(|(_, gate)| gate.destination == SectorId::DefenseGate)
            .expect("FrontierBay must contain a JumpGate to DefenseGate")
            .0
            .0
    };
    {
        let mut q = h
            .app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(h.app.world_mut())
            .expect("player must exist")
            .0 = defense_gate_pos;
    }
    h.tap_key(KeyCode::KeyJ);
    h.step(2);
    assert_eq!(
        h.app.world().resource::<ActiveSector>().current,
        SectorId::DefenseGate,
        "KeyJ on DefenseGate JumpGate must warp into DefenseGate"
    );

    h.tap_key(KeyCode::Tab);
    assert_eq!(
        *h.app.world().resource::<ControlMode>(),
        ControlMode::TacticalCommand
    );

    let turret_btn = find_spawned_button(&mut h.app, "ArmTurretPlacement(FlakBattery)", |action| {
        matches!(
            action,
            UiAction::ArmTurretPlacement(TurretKind::FlakBattery)
        )
    });
    h.click_entity(turret_btn);
    h.step(1);
    assert_eq!(
        h.app.world().resource::<FleetSelection>().pending_turret,
        Some(TurretKind::FlakBattery)
    );

    {
        let mut mouse = h.app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.clear();
        mouse.press(MouseButton::Right);
    }
    h.app.update();
    {
        let mut mouse = h.app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Right);
        mouse.clear();
    }
    h.app.update();

    assert!(
        h.app
            .world()
            .resource::<FleetSelection>()
            .pending_turret
            .is_none(),
        "RMB must cancel pending turret placement"
    );
    let input_after_turret_cancel = *h.app.world().resource::<PlayerInput>();
    assert!(!input_after_turret_cancel.fire_primary);
    assert!(!input_after_turret_cancel.launch_rockets_pressed);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::None
    );
}

#[test]
fn e2e_graphics_preset_custom_override_and_reset_settings() {
    let mut h = HeadlessClientHarness::build("e2e_graphics_preset_reset");

    // 1. Open Settings -> Graphics tab via hotkey + real spawned tab button.
    h.tap_key(KeyCode::KeyO);
    assert_eq!(
        h.app.world().resource::<UiState>().active_modal,
        ActiveModal::Settings
    );

    let gfx_tab_btn = find_spawned_button(&mut h.app, "SelectSettingsTab(Graphics)", |action| {
        matches!(action, UiAction::SelectSettingsTab(SettingsTab::Graphics))
    });
    h.click_entity(gfx_tab_btn);
    h.step(2);

    // 2. Apply Quality preset via real spawned button.
    let quality_btn = find_spawned_button(&mut h.app, "ApplyGraphicsPreset(Quality)", |action| {
        matches!(
            action,
            UiAction::ApplyGraphicsPreset(GraphicsPreset::Quality)
        )
    });
    h.click_entity(quality_btn);
    h.step(2);

    let settings = h.app.world().resource::<AppSettings>().0;
    assert_eq!(
        settings.active_graphics_preset(),
        Some(GraphicsPreset::Quality)
    );
    assert_eq!(settings.bloom_preset, BloomPreset::High);
    assert!(settings.graphics.articulated_parts);
    assert!(settings.graphics_preset_chosen);

    // 3. Override Articulated Parts -> OFF and assert Custom (`None`) while preset remains chosen.
    let articulated_off_btn =
        find_spawned_button(&mut h.app, "SetArticulatedParts(false)", |action| {
            matches!(action, UiAction::SetArticulatedParts(false))
        });
    h.click_entity(articulated_off_btn);
    h.step(2);

    let settings = h.app.world().resource::<AppSettings>().0;
    assert_eq!(settings.active_graphics_preset(), None);
    assert!(!settings.graphics.articulated_parts);
    assert!(settings.graphics_preset_chosen);

    // 4. Click ResetSettings and assert defaults are restored while keeping graphics_preset_chosen == true.
    let reset_btn = find_spawned_button(&mut h.app, "ResetSettings", |action| {
        matches!(action, UiAction::ResetSettings)
    });
    h.click_entity(reset_btn);
    h.step(2);

    let settings = h.app.world().resource::<AppSettings>().0;
    assert_eq!(
        settings,
        DisplaySettings {
            graphics_preset_chosen: true,
            ..DisplaySettings::default()
        }
    );
    assert_eq!(
        settings.active_graphics_preset(),
        Some(GraphicsPreset::Balanced)
    );
    assert!(settings.graphics_preset_chosen);
}
