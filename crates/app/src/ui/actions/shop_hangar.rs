//! Shop, Hangar, Settings, and Save/Load pointer-click action handlers.

use domain::config::{
    MAX_UPGRADE_TIER, SHIELD_MODULATOR_COMBAT_LOCK_SECS, ammo_pack_for, item_catalog,
    reactor_core_catalog, shield_modulator_def, weapon_emitter_def,
};
use domain::economy::{can_afford, can_purchase_item, can_upgrade_item};
use domain::equipment::can_equip_item;
use domain::models::InventoryItem;
use domain::progression::{
    AUTO_ROCKET_CPU_NAME, MAX_SHIP_UPGRADE_TIER, auto_rocket_cpu_cost, ship_hull_def,
    ship_upgrade_cost, ship_upgrade_name,
};
use domain::settings::DisplaySettings;
use sim::{
    PurchaseAmmoPackMessage, PurchaseAutoRocketCpuMessage, PurchaseItemMessage,
    PurchaseReactorMessage, PurchaseShieldModulatorMessage, PurchaseShipHullMessage,
    PurchaseSystemUpgradeMessage, PurchaseWeaponEmitterMessage, ResetHintsMessage,
    SelectShieldModulatorMessage, SelectShipHullMessage, SelectWeaponEmitterMessage,
    ToggleAutoRocketCpuMessage, ToggleEquipMessage, UpgradeItemMessage,
};

use crate::audio::{AudioCategory, UiSoundEvent};
use crate::save_io::{SaveUiCommand, list_save_files_in};

use super::super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED};
use super::super::toast::ToastKind;
use super::super::{ActiveModal, SettingsTab, UiAction};
use super::{ClickResult, UiActionMessages, UiActionResources, toast};

pub(super) fn handle_shop_and_hangar(
    action: &UiAction,
    res: &UiActionResources,
    msgs: &mut UiActionMessages,
    can_switch_modulator: bool,
) -> ClickResult {
    let out = match action {
        UiAction::BuyItem(id) => {
            let catalog = item_catalog();
            if let Some(shop_item) = catalog.iter().find(|i| &i.id == id) {
                let owned_ids: Vec<String> =
                    res.loadout.inventory.iter().map(|i| i.id.clone()).collect();
                if owned_ids.iter().any(|o| o == id) {
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if !can_purchase_item(res.progression.credits, shop_item, &owned_ids) {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        format!("Insufficient Credits for {}", shop_item.name),
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.buy_item.write(PurchaseItemMessage {
                        item_id: id.clone(),
                    });
                    let candidate = InventoryItem::from(shop_item.clone());
                    let mut preview_inv = res.loadout.inventory.clone();
                    preview_inv.push(candidate.clone());
                    let will_equip = can_equip_item(
                        &candidate,
                        &preview_inv,
                        &res.loadout.equipped_lasers,
                        &res.loadout.equipped_generators,
                        res.loadout.max_laser_slots(),
                        res.loadout.max_generator_slots(),
                        res.loadout.max_power_capacity(),
                    );
                    if will_equip {
                        toast(
                            &mut msgs.toasts,
                            ToastKind::Success,
                            format!("Bought {} (Equipped)", shop_item.name),
                        );
                    } else {
                        toast(
                            &mut msgs.toasts,
                            ToastKind::Warning,
                            format!(
                                "Bought {} (Sent to Hangar — Power/Slot Limit)",
                                shop_item.name
                            ),
                        );
                    }
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::BuyReactor(id) => {
            let reactors = reactor_core_catalog();
            if let Some(core) = reactors.iter().find(|r| &r.id == id) {
                if res.loadout.purchased_reactors.contains(&core.id) {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Warning,
                        format!("{} Already Installed", core.name),
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if !can_afford(res.progression.credits, core.price) {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        format!("Insufficient Credits for {}", core.name),
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.buy_reactor.write(PurchaseReactorMessage {
                        reactor_id: id.clone(),
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("Reactor Expanded: +{} MW", core.bonus_mw as u32),
                    );
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::BuyAmmo(pack_kind) => {
            let pack = ammo_pack_for(*pack_kind);
            if res.ammo.is_pack_full(*pack_kind) {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    format!("{} Ammo Full", pack.name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if !can_afford(res.progression.credits, pack.price) {
                toast(&mut msgs.toasts, ToastKind::Error, "Insufficient Credits");
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.buy_ammo
                    .write(PurchaseAmmoPackMessage { pack: *pack_kind });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("+{} {}", pack.amount, pack.name),
                );
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::BuyWeaponEmitter(emitter) => {
            let def = weapon_emitter_def(*emitter);
            if res.loadout.owns_weapon_emitter(*emitter) {
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if !can_afford(res.progression.credits, def.price) {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!("Insufficient Credits for {} Emitter", def.name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.buy_emitter
                    .write(PurchaseWeaponEmitterMessage { emitter: *emitter });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Unlocked & Activated {} Emitter", def.name),
                );
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::SelectWeaponEmitter(emitter) => {
            let def = weapon_emitter_def(*emitter);
            if res.loadout.owns_weapon_emitter(*emitter)
                && res.loadout.active_weapon_emitter != *emitter
            {
                msgs.select_emitter
                    .write(SelectWeaponEmitterMessage { emitter: *emitter });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    format!("Weapon Emitter: {}", def.name),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::BuyShieldModulator(modulator) => {
            let def = shield_modulator_def(*modulator);
            if res.loadout.owns_shield_modulator(*modulator) {
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if !can_afford(res.progression.credits, def.price) {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!("Insufficient Credits for {} Modulator", def.name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.buy_modulator.write(PurchaseShieldModulatorMessage {
                    modulator: *modulator,
                });
                if can_switch_modulator {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("Unlocked & Activated {} Shield Modulator", def.name),
                    );
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Warning,
                        format!(
                            "Unlocked {} Shield Modulator (Equip out of combat in Hangar)",
                            def.name
                        ),
                    );
                }
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::SelectShieldModulator(modulator) => {
            let def = shield_modulator_def(*modulator);
            if !res.loadout.owns_shield_modulator(*modulator)
                || res.loadout.active_shield_modulator == *modulator
            {
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if !can_switch_modulator {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!(
                        "Cannot switch Shield Modulator while in combat (wait {:.0}s or dock at Base)",
                        SHIELD_MODULATOR_COMBAT_LOCK_SECS
                    ),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.select_modulator.write(SelectShieldModulatorMessage {
                    modulator: *modulator,
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Shield Modulator: {}", def.name),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::BuyShipHull(hull) => {
            let def = ship_hull_def(*hull);
            if res.loadout.owns_hull(*hull) {
                if res.loadout.active_hull != *hull {
                    msgs.select_hull
                        .write(SelectShipHullMessage { hull: *hull });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("Switched Hull: {}", def.name),
                    );
                    (FLASH_CYAN, Some(UiSoundEvent::Success))
                } else {
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else if !can_afford(res.progression.credits, def.price) {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!("Insufficient Credits for {}", def.name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.buy_hull.write(PurchaseShipHullMessage { hull: *hull });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Commissioned: {}", def.name),
                );
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::SelectShipHull(hull) => {
            let def = ship_hull_def(*hull);
            if res.loadout.owns_hull(*hull) && res.loadout.active_hull != *hull {
                msgs.select_hull
                    .write(SelectShipHullMessage { hull: *hull });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Switched Hull: {}", def.name),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::BuySystemUpgrade(kind) => {
            let cur = res.loadout.system_upgrades.tier(*kind);
            let name = ship_upgrade_name(*kind);
            if cur >= MAX_SHIP_UPGRADE_TIER {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    format!("{name} is Already Max Tier"),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                let next_tier = cur + 1;
                let cost = ship_upgrade_cost(*kind, next_tier);
                if res.progression.credits >= cost.credits && res.progression.scrap >= cost.scrap {
                    msgs.buy_sys_upg
                        .write(PurchaseSystemUpgradeMessage { kind: *kind });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("{name} Upgraded (Tier {next_tier}/{MAX_SHIP_UPGRADE_TIER})"),
                    );
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Credits or Scrap",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            }
        }
        UiAction::BuyAutoRocketCpu => {
            if res.loadout.auto_rocket_cpu_unlocked {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    format!("{AUTO_ROCKET_CPU_NAME} Already Installed"),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                let cost = auto_rocket_cpu_cost();
                if res.progression.credits >= cost.credits && res.progression.scrap >= cost.scrap {
                    msgs.buy_auto_rocket.write(PurchaseAutoRocketCpuMessage);
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("Installed {AUTO_ROCKET_CPU_NAME} (Auto-Fire ON)"),
                    );
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Credits or Scrap",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            }
        }
        UiAction::ToggleAutoRocketCpu => {
            if !res.loadout.auto_rocket_cpu_unlocked {
                return None;
            }
            let next_enabled = !res.loadout.auto_rocket_cpu_enabled;
            msgs.toggle_auto_rocket.write(ToggleAutoRocketCpuMessage);
            toast(
                &mut msgs.toasts,
                ToastKind::Info,
                if next_enabled {
                    "Auto-Rocket CPU: ON"
                } else {
                    "Auto-Rocket CPU: OFF"
                },
            );
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ToggleEquip(id) => {
            let name = res
                .loadout
                .inventory
                .iter()
                .find(|i| &i.id == id)
                .map_or("Item", |i| i.name.as_str());
            if res.loadout.is_equipped(id) {
                msgs.toggle_equip.write(ToggleEquipMessage {
                    item_id: id.clone(),
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Unequipped {name}"),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else if res.loadout.can_equip_owned(id) {
                msgs.toggle_equip.write(ToggleEquipMessage {
                    item_id: id.clone(),
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Equipped {name}"),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    "Reactor Power or Slot Limit Exceeded",
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::UpgradeItem(id) => {
            if let Some(item) = res.loadout.inventory.iter().find(|i| &i.id == id) {
                if item.tier >= MAX_UPGRADE_TIER {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Warning,
                        format!("{} is Already Max Tier", item.name),
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if can_upgrade_item(item, res.progression.credits, res.progression.scrap) {
                    msgs.upgrade_item.write(UpgradeItemMessage {
                        item_id: id.clone(),
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("Upgraded {} to Tier {} (+15%)", item.name, item.tier + 1),
                    );
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Scrap or Credits",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        _ => return None,
    };
    Some(out)
}

pub(super) fn handle_settings_and_save(
    action: &UiAction,
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
) -> ClickResult {
    let out = match action {
        UiAction::SetUiScale(scale) => {
            let prev = res.settings.0.sanitized().ui_scale;
            res.settings.ui_scale = *scale;
            res.settings.0 = res.settings.0.sanitized();
            if (res.settings.ui_scale - prev).abs() < 0.001 {
                return None;
            }
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetCameraZoom(zoom) => {
            res.settings.camera_zoom = *zoom;
            res.settings.0 = res.settings.0.sanitized();
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetFpsLimit(limit) => {
            res.settings.fps_limit = *limit;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetBloomPreset(preset) => {
            res.settings.bloom_preset = *preset;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ChooseFirstBootGraphicsPreset(preset) => {
            res.settings.0.apply_graphics_preset(*preset);
            res.ui_state.active_modal = ActiveModal::None;
            res.ui_state.modal_dirty = true;
            toast(
                &mut msgs.toasts,
                ToastKind::Info,
                format!(
                    "Graphics Preset: {} (adjustable anytime in Settings [O])",
                    preset.label()
                ),
            );
            (FLASH_CYAN, Some(UiSoundEvent::Success))
        }
        UiAction::ApplyGraphicsPreset(preset) => {
            res.settings.0.apply_graphics_preset(*preset);
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetBackdropQuality(q) => {
            res.settings.graphics.backdrop_quality = *q;
            res.settings.graphics_preset_chosen = true;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShieldShaderMode(m) => {
            res.settings.graphics.shield_shaders = *m;
            res.settings.graphics_preset_chosen = true;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetRibbonQuality(q) => {
            res.settings.graphics.engine_ribbons = *q;
            res.settings.graphics_preset_chosen = true;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetLightPoolMode(m) => {
            res.settings.graphics.light_pools = *m;
            res.settings.graphics_preset_chosen = true;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetArticulatedParts(enabled) => {
            res.settings.graphics.articulated_parts = *enabled;
            res.settings.graphics_preset_chosen = true;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetVfxDensity(d) => {
            res.settings.graphics.vfx_density = *d;
            res.settings.graphics_preset_chosen = true;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetScreenShake(enabled) => {
            res.settings.screen_shake = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowFpsOverlay(enabled) => {
            res.settings.show_fps_overlay = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowDamageNumbers(enabled) => {
            res.settings.show_damage_numbers = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowTooltips(enabled) => {
            res.settings.show_tooltips = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowHints(enabled) => {
            res.settings.show_hints = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ResetHints => {
            msgs.reset_hints.write(ResetHintsMessage);
            toast(
                &mut msgs.toasts,
                ToastKind::Info,
                "Contextual hints reset — they will reappear on next visit",
            );
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::SetMinimapSize(size) => {
            if res.settings.hud.minimap_size == *size {
                return None;
            }
            res.settings.hud.minimap_size = *size;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ShrinkMinimap => {
            res.minimap_pan.suppress_world_click_until_lmb_release = true;
            let next = res.settings.hud.minimap_size.smaller();
            if next == res.settings.hud.minimap_size {
                return None;
            }
            res.settings.hud.minimap_size = next;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::GrowMinimap => {
            res.minimap_pan.suppress_world_click_until_lmb_release = true;
            let next = res.settings.hud.minimap_size.larger();
            if next == res.settings.hud.minimap_size {
                return None;
            }
            res.settings.hud.minimap_size = next;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowShipBars(enabled) => {
            res.settings.hud.show_ship_bars = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowFleetStrip(enabled) => {
            res.settings.hud.show_fleet_strip = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowModePill(enabled) => {
            res.settings.hud.show_mode_pill = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowControlsButton(enabled) => {
            res.settings.hud.show_controls_button = *enabled;
            if !*enabled {
                res.ui_state.show_controls = false;
            }
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetAudioMasterEnabled(enabled) => {
            res.settings.audio.master_enabled = *enabled;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, (*enabled).then_some(UiSoundEvent::Success))
        }
        UiAction::SetAudioMasterVolume(vol) => {
            res.settings.audio.master_volume = *vol;
            res.settings.0 = res.settings.0.sanitized();
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, (*vol > 0.0).then_some(UiSoundEvent::Success))
        }
        UiAction::SetAudioCategory { category, enabled } => {
            match *category {
                AudioCategory::Weapons => res.settings.audio.weapons_sfx = *enabled,
                AudioCategory::Explosions => res.settings.audio.explosions_sfx = *enabled,
                AudioCategory::Abilities => res.settings.audio.abilities_sfx = *enabled,
                AudioCategory::LootAndWarp => res.settings.audio.loot_and_warp_sfx = *enabled,
                AudioCategory::DamageAlerts => res.settings.audio.damage_alerts_sfx = *enabled,
                AudioCategory::Ui => res.settings.audio.ui_sfx = *enabled,
            }
            res.ui_state.modal_dirty = true;
            let sound = if *enabled {
                Some(UiSoundEvent::PreviewCategory(*category))
            } else {
                Some(UiSoundEvent::Click)
            };
            (FLASH_CYAN, sound)
        }
        UiAction::ResetSettings => {
            res.settings.0 = DisplaySettings {
                graphics_preset_chosen: true,
                ..DisplaySettings::default()
            };
            res.ui_state.modal_dirty = true;
            toast(
                &mut msgs.toasts,
                ToastKind::Success,
                "Settings Reset to Defaults",
            );
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        UiAction::SelectSettingsTab(tab) => {
            res.ui_state.settings_tab = *tab;
            res.save_state.reset_confirm_armed = false;
            if *tab == SettingsTab::SaveData {
                res.save_state.cached_save_files = list_save_files_in(res.saves_dir());
            }
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SaveNow => {
            msgs.save_cmd.write(SaveUiCommand::SaveNow);
            (FLASH_GREEN, None)
        }
        UiAction::ExportSave => {
            msgs.save_cmd.write(SaveUiCommand::ExportSave);
            (FLASH_CYAN, None)
        }
        UiAction::RefreshSaveList => {
            msgs.save_cmd.write(SaveUiCommand::RefreshList);
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ImportSaveFile(filename) => {
            msgs.save_cmd
                .write(SaveUiCommand::ImportFile(filename.clone()));
            (FLASH_CYAN, None)
        }
        UiAction::ResetProgressClick => {
            if !res.save_state.reset_confirm_armed {
                res.save_state.reset_confirm_armed = true;
                res.ui_state.modal_dirty = true;
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                msgs.save_cmd.write(SaveUiCommand::ConfirmResetProgress);
                (FLASH_RED, Some(UiSoundEvent::Success))
            }
        }
        _ => return None,
    };
    Some(out)
}
