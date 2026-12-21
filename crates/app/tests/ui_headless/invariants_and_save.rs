//! Test Groups D & E: Structural UI invariants (`Pickable::IGNORE` on button child `Text`,
//! `UiScrollable` + `Hovered` + `MouseWheel` scrollability) and isolated Save/Export/Reset hygiene.

use std::fs;
use std::path::Path;

use app::camera::LiveCameraState;
use app::input::{ControlMode, FleetSelection};
use app::save_io::{SaveRuntimeState, SaveUiCommand};
use app::settings::AppSettings;
use app::ui::{
    ActiveModal, BlocksWorldInput, EmpireTab, HudAlertFeed, HudAnimationState, MinimapPanState,
    QuestsTab, SettingsTab, ShopTab, UiButton, UiScrollable, UiState,
};
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, ScrollPosition};
use domain::empire::AlertSeverity;
use domain::models::InventoryItem;
use domain::quests::ContextualHintId;
use domain::sector::SectorId;
use sim::{
    DefenseGateVictoryMessage, DefensePhase, DefenseWaveState, EmpireAlertMessage, PlayerLoadout,
    PlayerProgression,
};

use super::harness::HeadlessClientHarness;

fn collect_descendants(world: &World, root: Entity, out: &mut Vec<Entity>) {
    let Some(children) = world.get::<Children>(root) else {
        return;
    };
    for child in children.iter() {
        out.push(child);
        collect_descendants(world, child, out);
    }
}

fn assert_button_texts_ignore_picking(app: &mut App, context: &str) {
    let buttons: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<UiButton>>();
        q.iter(app.world()).collect()
    };
    assert!(
        !buttons.is_empty(),
        "[{context}] expected at least one UiButton in UI tree"
    );

    let mut descendants = Vec::new();
    for btn in buttons {
        descendants.clear();
        collect_descendants(app.world(), btn, &mut descendants);
        for &desc in &descendants {
            if app.world().get::<Text>(desc).is_some() {
                let pickable = app.world().get::<Pickable>(desc);
                assert_eq!(
                    pickable,
                    Some(&Pickable::IGNORE),
                    "[{context}] UiButton ({btn:?}) descendant Text ({desc:?}) must carry Pickable::IGNORE"
                );
            }
        }
    }
}

fn assert_modal_scrollable_and_wheel_scrolls(h: &mut HeadlessClientHarness, context: &str) {
    let scroll_entities: Vec<Entity> = {
        let mut q = h.app.world_mut().query_filtered::<Entity, (
            With<UiScrollable>,
            With<Hovered>,
            With<ScrollPosition>,
            Without<BlocksWorldInput>,
        )>();
        q.iter(h.app.world()).collect()
    };
    assert!(
        !scroll_entities.is_empty(),
        "[{context}] expected at least one modal UiScrollable paired with Hovered + ScrollPosition"
    );

    let target = scroll_entities[0];
    {
        let mut entity_mut = h.app.world_mut().entity_mut(target);
        entity_mut.insert(Hovered(true));
        let mut computed = entity_mut.get_mut::<ComputedNode>().unwrap();
        computed.size = Vec2::new(640.0, 320.0);
        computed.content_size = Vec2::new(640.0, 1280.0);
        computed.inverse_scale_factor = 1.0;
        entity_mut.get_mut::<ScrollPosition>().unwrap().y = 0.0;
    }

    h.app.world_mut().write_message(MouseWheel {
        unit: MouseScrollUnit::Line,
        x: 0.0,
        y: -3.0,
        window: Entity::PLACEHOLDER,
        phase: TouchPhase::Moved,
    });
    h.step(1);

    let scroll_y = h.app.world().get::<ScrollPosition>(target).unwrap().y;
    assert!(
        scroll_y > 0.0,
        "[{context}] MouseWheel down must increase ScrollPosition.y on modal UiScrollable (got {scroll_y})"
    );
}

#[test]
fn all_hud_and_modal_tabs_satisfy_pickable_ignore_and_scrollable_invariants() {
    let mut h = HeadlessClientHarness::build("ui_invariants");

    // 1. Main HUD startup tree.
    assert_button_texts_ignore_picking(&mut h.app, "Startup HUD");

    // 2. Shop modal across all 9 tabs.
    for tab in [
        ShopTab::All,
        ShopTab::Ships,
        ShopTab::Fleet,
        ShopTab::Systems,
        ShopTab::Lasers,
        ShopTab::Shields,
        ShopTab::Engines,
        ShopTab::Reactors,
        ShopTab::Ammo,
    ] {
        {
            let mut ui = h.app.world_mut().resource_mut::<UiState>();
            ui.active_modal = ActiveModal::Shop;
            ui.shop_tab = tab;
            ui.modal_dirty = true;
        }
        h.step(1);
        let ctx = format!("Shop::{tab:?}");
        assert_button_texts_ignore_picking(&mut h.app, &ctx);
        assert_modal_scrollable_and_wheel_scrolls(&mut h, &ctx);
    }

    // 3. Hangar modal (seed an owned item so the Hangar item grid + Equip/Upgrade buttons spawn).
    {
        let item = domain::config::item_catalog()
            .into_iter()
            .find(|i| i.id == "las_1")
            .expect("las_1 exists in catalog");
        h.app
            .world_mut()
            .resource_mut::<PlayerLoadout>()
            .inventory
            .push(InventoryItem::from(item));
        let mut ui = h.app.world_mut().resource_mut::<UiState>();
        ui.active_modal = ActiveModal::Hangar;
        ui.modal_dirty = true;
    }
    h.step(1);
    assert_button_texts_ignore_picking(&mut h.app, "Hangar");
    assert_modal_scrollable_and_wheel_scrolls(&mut h, "Hangar");

    // 4. Settings modal across all 5 tabs.
    for tab in [
        SettingsTab::Display,
        SettingsTab::Graphics,
        SettingsTab::Hud,
        SettingsTab::Audio,
        SettingsTab::SaveData,
    ] {
        {
            let mut ui = h.app.world_mut().resource_mut::<UiState>();
            ui.active_modal = ActiveModal::Settings;
            ui.settings_tab = tab;
            ui.modal_dirty = true;
        }
        h.step(1);
        let ctx = format!("Settings::{tab:?}");
        assert_button_texts_ignore_picking(&mut h.app, &ctx);
        if matches!(
            tab,
            SettingsTab::Graphics | SettingsTab::Hud | SettingsTab::Audio | SettingsTab::SaveData
        ) {
            assert_modal_scrollable_and_wheel_scrolls(&mut h, &ctx);
        }
    }

    // 5. Empire modal across all 3 tabs.
    for tab in [
        EmpireTab::Outposts,
        EmpireTab::Economy,
        EmpireTab::Operations,
    ] {
        {
            let mut ui = h.app.world_mut().resource_mut::<UiState>();
            ui.active_modal = ActiveModal::Empire;
            ui.empire_tab = tab;
            ui.modal_dirty = true;
        }
        h.step(1);
        let ctx = format!("Empire::{tab:?}");
        assert_button_texts_ignore_picking(&mut h.app, &ctx);
        if matches!(tab, EmpireTab::Outposts | EmpireTab::Operations) {
            assert_modal_scrollable_and_wheel_scrolls(&mut h, &ctx);
        }
    }

    // 6. Quests & Guide modal across both tabs.
    for tab in [QuestsTab::Quests, QuestsTab::Guide] {
        {
            let mut ui = h.app.world_mut().resource_mut::<UiState>();
            ui.active_modal = ActiveModal::Quests;
            ui.quests_tab = tab;
            ui.modal_dirty = true;
        }
        h.step(1);
        let ctx = format!("Quests::{tab:?}");
        assert_button_texts_ignore_picking(&mut h.app, &ctx);
        assert_modal_scrollable_and_wheel_scrolls(&mut h, &ctx);
    }

    // 7. Mandatory modals: DefenseVictory & GraphicsFirstBoot.
    {
        h.app.world_mut().resource_mut::<DefenseWaveState>().phase = DefensePhase::Victory;
        let mut ui = h.app.world_mut().resource_mut::<UiState>();
        ui.defense_victory_summary = Some(DefenseGateVictoryMessage {
            first_time_mastery: true,
            total_clears: 1,
            core_hp_ratio: 1.0,
            credits: 100_000,
            scrap: 200,
            ore: 400,
            rockets: 25,
        });
        ui.active_modal = ActiveModal::DefenseVictory;
        ui.modal_dirty = true;
    }
    h.step(1);
    assert_button_texts_ignore_picking(&mut h.app, "DefenseVictory");

    {
        h.app.world_mut().resource_mut::<DefenseWaveState>().phase = DefensePhase::Inactive;
        let mut ui = h.app.world_mut().resource_mut::<UiState>();
        ui.active_modal = ActiveModal::GraphicsFirstBoot;
        ui.modal_dirty = true;
    }
    h.step(1);
    assert_button_texts_ignore_picking(&mut h.app, "GraphicsFirstBoot");
}

fn dir_entries_snapshot(path: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

#[test]
fn save_export_and_reset_clears_all_transient_client_state_isolated_to_temp_dir() {
    let repo_saves_before = dir_entries_snapshot(Path::new("saves"));
    let settings_mtime_before = fs::metadata("spacegame_settings.json")
        .ok()
        .and_then(|m| m.modified().ok());

    let mut h = HeadlessClientHarness::build("save_reset_hygiene");
    h.app
        .world_mut()
        .resource_mut::<PlayerProgression>()
        .credits = 99_999;

    // Dirty every transient client resource tracked by `clear_transient_client_state`.
    {
        let mut ui = h.app.world_mut().resource_mut::<UiState>();
        ui.active_modal = ActiveModal::Empire;
        ui.quests_tab = QuestsTab::Guide;
        ui.quests_page = 1;
        ui.empire_redeploy_source = Some((SectorId::AmberBelt, 10));
        ui.empire_redeploy_dest = Some((SectorId::CrimsonRift, 20));
        ui.empire_highlight_hub = Some((SectorId::AmberBelt, 10));
        ui.show_outpost_bar = true;
        ui.pinned_tracker_collapsed = true;
        ui.active_hint = Some(ContextualHintId::Shop);
        ui.pending_hints.push(ContextualHintId::EmpireCommand);
        ui.defense_victory_summary = Some(DefenseGateVictoryMessage {
            first_time_mastery: false,
            total_clears: 2,
            core_hp_ratio: 0.75,
            credits: 50_000,
            scrap: 100,
            ore: 200,
            rockets: 10,
        });
    }
    {
        let mut sel = h.app.world_mut().resource_mut::<FleetSelection>();
        sel.set_selected(vec![42, 43]);
        sel.attack_move_armed = true;
        sel.selected_hub_id = Some(10);
        sel.selected_factory_id = Some(11);
        sel.control_groups[0] = vec![42];
    }
    h.app
        .world_mut()
        .resource_mut::<HudAlertFeed>()
        .push(&EmpireAlertMessage {
            severity: AlertSeverity::Critical,
            sector: SectorId::AmberBelt,
            hub_id: Some(10),
            title: "Raid Alert".to_string(),
            detail: "Outpost under attack".to_string(),
        });
    *h.app.world_mut().resource_mut::<ControlMode>() = ControlMode::TacticalCommand;
    {
        let mut pan = h.app.world_mut().resource_mut::<MinimapPanState>();
        pan.active = true;
        pan.suppress_world_click_until_lmb_release = true;
    }
    {
        let mut anim = h.app.world_mut().resource_mut::<HudAnimationState>();
        anim.hp_ratio = 0.25;
        anim.raid_banner_timer = 4.5;
    }
    {
        let mut cam = h.app.world_mut().resource_mut::<LiveCameraState>();
        cam.pilot_zoom = 1.65;
        cam.tactical_focus = Vec2::new(3_000.0, 2_500.0);
        cam.is_panning = true;
    }

    // 1. Export save into the isolated temp directory.
    h.app.world_mut().write_message(SaveUiCommand::ExportSave);
    h.step(2);

    let temp_files = dir_entries_snapshot(h.temp_dir.path());
    assert!(
        temp_files
            .iter()
            .any(|f| f.starts_with("export_") && f.ends_with(".json")),
        "ExportSave must write an export_*.json inside isolated temp dir, got {temp_files:?}"
    );
    assert!(
        !h.app
            .world()
            .resource::<SaveRuntimeState>()
            .cached_save_files
            .is_empty()
    );

    // 2. Trigger progress reset and step so both save_io and sim reset + post-reset autosave run.
    h.app
        .world_mut()
        .write_message(SaveUiCommand::ConfirmResetProgress);
    h.step(3);

    // 3. Assert every transient client state was cleanly cleared.
    let ui = h.app.world().resource::<UiState>();
    assert_eq!(ui.active_modal, ActiveModal::None);
    assert_eq!(ui.quests_tab, QuestsTab::Quests);
    assert_eq!(ui.quests_page, 0);
    assert!(ui.empire_redeploy_source.is_none());
    assert!(ui.empire_redeploy_dest.is_none());
    assert!(ui.empire_highlight_hub.is_none());
    assert!(!ui.show_outpost_bar);
    assert!(!ui.pinned_tracker_collapsed);
    assert!(ui.active_hint.is_none());
    assert!(ui.pending_hints.is_empty());
    assert!(ui.defense_victory_summary.is_none());

    let sel = h.app.world().resource::<FleetSelection>();
    assert!(sel.selected_unit_ids.is_empty());
    assert!(!sel.has_any_tracked_units());
    assert!(!sel.attack_move_armed);
    assert!(sel.selected_hub_id.is_none());
    assert!(sel.selected_factory_id.is_none());

    assert!(h.app.world().resource::<HudAlertFeed>().is_empty());
    assert_eq!(*h.app.world().resource::<ControlMode>(), ControlMode::Pilot);
    assert!(!h.app.world().resource::<MinimapPanState>().blocks_world());

    let anim = h.app.world().resource::<HudAnimationState>();
    assert!((anim.hp_ratio - 1.0).abs() < 1e-4);
    assert!((anim.raid_banner_timer - 0.0).abs() < 1e-4);

    let expected_zoom = h.app.world().resource::<AppSettings>().camera_zoom;
    let cam = h.app.world().resource::<LiveCameraState>();
    assert!((cam.pilot_zoom - expected_zoom).abs() < 1e-4);
    assert!(!cam.is_panning);

    // Sim progression reset + post-reset autosave written inside temp dir only.
    assert_eq!(h.app.world().resource::<PlayerProgression>().credits, 0);
    assert!(
        h.temp_dir.path().join("autosave.json").exists(),
        "post-reset autosave must be written inside temp dir"
    );

    // 4. Verify zero pollution in repo root `saves/` or `spacegame_settings.json`.
    let repo_saves_after = dir_entries_snapshot(Path::new("saves"));
    let settings_mtime_after = fs::metadata("spacegame_settings.json")
        .ok()
        .and_then(|m| m.modified().ok());
    assert_eq!(repo_saves_before, repo_saves_after);
    assert_eq!(settings_mtime_before, settings_mtime_after);
}
