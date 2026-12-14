//! Modal lifecycle (`rebuild_modal_if_dirty`), modal pause sync, hotkeys, hover audio,
//! and wave/outpost toast relays.
//!
//! Defers `FleetRosterEntry` collection & sorting strictly to Shop/Hangar rebuilds and tracks
//! `EmpireOverviewCache::revision` to avoid redundant per-frame allocations and modal respawns.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::Button as UiButton;
use domain::combat::is_destroyed;
use domain::equipment::can_switch_shield_modulator;
use domain::fleet::FleetAssignment;
use domain::industry::structure_stats;
use domain::sector::sector_definition;
use sim::{
    AmmoStock, ConquestState, DefenseCoreDestroyedMessage, DefenseGateVictoryMessage, DefensePhase,
    DefenseWaveClearedMessage, DefenseWaveStartedMessage, DefenseWaveState, EmpireOverviewCache,
    EmpireReserveState, FleetTransitRegistry, FleetUnit, Health, LastHitTime,
    OutpostRaidStartedMessage, OutpostStructureDestroyedMessage, OutpostStructurePlacedMessage,
    Player, PlayerLoadout, PlayerProgression, Position2D, SectorLiberatedMessage, SectorRegistry,
    Shield, SimPaused, StrongholdCore, WorldConfig, from_bevy_vec2,
};

use crate::audio::UiSoundEvent;
use crate::save_io::{SaveRuntimeState, list_save_files};
use crate::settings::AppSettings;

use super::theme::UiButtonStyle;
use super::toast::{ToastKind, UiToastMessage};
use super::{
    ActiveModal, FleetRosterEntry, ModalRoot, UiState, dev_bar, empire_modal, hangar, hud,
    settings_modal, shop, victory_modal,
};

pub(super) fn handle_defense_victory_system(
    defense_state: Res<DefenseWaveState>,
    mut victory_msgs: MessageReader<DefenseGateVictoryMessage>,
    mut ui_state: ResMut<UiState>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    for msg in victory_msgs.read() {
        ui_state.defense_victory_summary = Some(*msg);
        ui_state.active_modal = ActiveModal::DefenseVictory;
        ui_state.modal_dirty = true;
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text: if msg.first_time_mastery {
                "GALAXY DEFENSE GATE CLEARED! PERMANENT MASTERY UNLOCKED (+15% TURRET/FLEET)!"
                    .to_string()
            } else {
                format!("GALAXY DEFENSE GATE CLEARED! (+{} C)", msg.credits)
            },
        });
    }

    if ui_state.active_modal == ActiveModal::DefenseVictory
        && defense_state.phase != DefensePhase::Victory
    {
        ui_state.active_modal = ActiveModal::None;
        ui_state.defense_victory_summary = None;
        ui_state.modal_dirty = true;
    }
}

pub(super) fn handle_ui_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<AppSettings>,
    mut ui_state: ResMut<UiState>,
    mut save_state: ResMut<SaveRuntimeState>,
    mut controls_q: Query<&mut Node, (With<hud::ControlsPanel>, Without<dev_bar::DevBarPanel>)>,
    mut dev_q: Query<&mut Node, (With<dev_bar::DevBarPanel>, Without<hud::ControlsPanel>)>,
) {
    // Modal Guard: Gate Cleared victory modal requires an explicit Extract or Continue Endless click.
    if ui_state.active_modal != ActiveModal::DefenseVictory {
        if keys.just_pressed(KeyCode::Escape) && ui_state.active_modal != ActiveModal::None {
            ui_state.active_modal = ActiveModal::None;
            save_state.reset_confirm_armed = false;
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyB) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Shop {
                ActiveModal::None
            } else {
                ActiveModal::Shop
            };
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyI) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Hangar {
                ActiveModal::None
            } else {
                ActiveModal::Hangar
            };
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyO) || keys.just_pressed(KeyCode::F10) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Settings {
                ActiveModal::None
            } else {
                save_state.cached_save_files = list_save_files();
                ActiveModal::Settings
            };
            save_state.reset_confirm_armed = false;
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyM) || keys.just_pressed(KeyCode::F2) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Empire {
                ActiveModal::None
            } else {
                ActiveModal::Empire
            };
            ui_state.modal_dirty = true;
        }
    }

    if keys.just_pressed(KeyCode::Backquote) {
        ui_state.show_dev_bar = !ui_state.show_dev_bar;
    }

    if let Ok(mut node) = controls_q.single_mut() {
        let next = if ui_state.show_controls && settings.hud.show_controls_button {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != next {
            node.display = next;
        }
    }
    if let Ok(mut node) = dev_q.single_mut() {
        let next = if ui_state.show_dev_bar {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != next {
            node.display = next;
        }
    }
}

/// Emits a soft UI hover tick only on the newly-hovered rising edge of enabled buttons.
#[allow(clippy::type_complexity)]
pub(super) fn play_ui_hover_sound_system(
    hovered_q: Query<(Ref<Hovered>, &UiButtonStyle), (Changed<Hovered>, With<UiButton>)>,
    mut ui_sound: MessageWriter<UiSoundEvent>,
) {
    if hovered_q
        .iter()
        .any(|(hovered, style)| hovered.get() && !hovered.is_added() && !style.disabled)
    {
        ui_sound.write(UiSoundEvent::Hover);
    }
}

pub(super) fn sync_sim_pause(ui_state: Res<UiState>, mut paused: ResMut<SimPaused>) {
    let should_pause = ui_state.active_modal != ActiveModal::None;
    if paused.0 != should_pause {
        paused.0 = should_pause;
    }
}

#[derive(Default)]
pub(super) struct ModalRebuildTracker {
    last_wing_count: usize,
    last_empire_revision: u64,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ModalRebuildResources<'w> {
    conquest_state: Res<'w, ConquestState>,
    sim_time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    settings: Res<'w, AppSettings>,
    save_state: Res<'w, SaveRuntimeState>,
    progression: Res<'w, PlayerProgression>,
    loadout: Res<'w, PlayerLoadout>,
    ammo: Res<'w, AmmoStock>,
    empire_cache: Res<'w, EmpireOverviewCache>,
    transit_registry: Res<'w, FleetTransitRegistry>,
    reserve_state: Res<'w, EmpireReserveState>,
    sector_registry: Res<'w, SectorRegistry>,
    defense_state: Res<'w, DefenseWaveState>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn rebuild_modal_if_dirty(
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    res: ModalRebuildResources,
    player_q: Query<(&Position2D, &LastHitTime), With<Player>>,
    fleet_q: Query<(&FleetUnit, &Health, &Shield)>,
    sh_cores_q: Query<(&StrongholdCore, &Health)>,
    mut tracker: Local<ModalRebuildTracker>,
    existing_modal_q: Query<Entity, With<ModalRoot>>,
) {
    let active_modal = ui_state.active_modal;
    match active_modal {
        ActiveModal::None => {}
        ActiveModal::Shop | ActiveModal::Hangar => {
            let wing_count = fleet_q
                .iter()
                .filter(|(u, hp, _)| {
                    !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
                })
                .count();
            let fleet_changed = wing_count != tracker.last_wing_count;
            tracker.last_wing_count = wing_count;
            if res.progression.is_changed()
                || res.loadout.is_changed()
                || res.ammo.is_changed()
                || fleet_changed
            {
                ui_state.modal_dirty = true;
            }
        }
        ActiveModal::Settings => {
            if res.settings.is_changed() {
                ui_state.modal_dirty = true;
            }
        }
        ActiveModal::Empire => {
            let rev_changed = res.empire_cache.revision != tracker.last_empire_revision;
            if rev_changed
                || res.transit_registry.is_changed()
                || res.reserve_state.is_changed()
                || res.sector_registry.is_changed()
                || res.defense_state.is_changed()
                || res.conquest_state.is_changed()
            {
                tracker.last_empire_revision = res.empire_cache.revision;
                ui_state.modal_dirty = true;
            }
        }
        ActiveModal::DefenseVictory => {}
    }

    if !ui_state.modal_dirty {
        return;
    }
    ui_state.modal_dirty = false;

    for entity in &existing_modal_q {
        commands.entity(entity).despawn();
    }

    match active_modal {
        ActiveModal::None => {}
        ActiveModal::Shop | ActiveModal::Hangar => {
            // Collect & sort FlagshipWing roster ONLY when Shop or Hangar is actively rebuilding
            let mut roster: Vec<FleetRosterEntry> = fleet_q
                .iter()
                .filter(|(u, hp, _)| {
                    !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
                })
                .map(|(u, hp, sh)| FleetRosterEntry {
                    id: u.id,
                    kind: u.kind,
                    hp: hp.current,
                    max_hp: hp.max,
                    shield: sh.current,
                    max_shield: sh.max,
                })
                .collect();
            roster.sort_by_key(|e| e.id);
            tracker.last_wing_count = roster.len();

            let can_switch_modulator = player_q.single().ok().is_some_and(|(pos, last_hit)| {
                let in_safe_zone = res.config.is_in_safe_zone(from_bevy_vec2(pos.0));
                let secs_since_damage = (res.sim_time.elapsed_secs_f64() - last_hit.0) as f32;
                can_switch_shield_modulator(in_safe_zone, secs_since_damage)
            });

            if active_modal == ActiveModal::Shop {
                shop::spawn_shop_modal(
                    &mut commands,
                    ui_state.shop_tab,
                    &res.progression,
                    &res.loadout,
                    &res.ammo,
                    &roster,
                    can_switch_modulator,
                );
            } else {
                hangar::spawn_hangar_modal(
                    &mut commands,
                    &res.progression,
                    &res.loadout,
                    &roster,
                    can_switch_modulator,
                );
            }
        }
        ActiveModal::Settings => {
            settings_modal::spawn_settings_modal(
                &mut commands,
                ui_state.settings_tab,
                &res.settings.0,
                &res.save_state,
            );
        }
        ActiveModal::Empire => {
            tracker.last_empire_revision = res.empire_cache.revision;
            let live_siege_sector = sh_cores_q
                .iter()
                .find(|(_, hp)| !is_destroyed(hp.current))
                .map(|(core, _)| core.sector);
            empire_modal::spawn_empire_modal(
                &mut commands,
                &ui_state,
                &res.empire_cache,
                &res.transit_registry,
                &res.reserve_state,
                &res.sector_registry,
                &res.defense_state,
                &res.conquest_state,
                live_siege_sector,
            );
        }
        ActiveModal::DefenseVictory => {
            if let Some(summary) = ui_state.defense_victory_summary {
                victory_modal::spawn_defense_victory_modal(&mut commands, &summary);
            }
        }
    }
}

pub(super) fn defense_wave_toasts_system(
    mut started: MessageReader<DefenseWaveStartedMessage>,
    mut cleared: MessageReader<DefenseWaveClearedMessage>,
    mut core_destroyed: MessageReader<DefenseCoreDestroyedMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    for msg in started.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Warning,
            text: format!("WAVE {} INCOMING — DEFEND THE WARP CORE!", msg.wave),
        });
    }
    for msg in cleared.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text: format!(
                "WAVE {} CLEARED! +{} C  +{} Scrap  +{} Rockets",
                msg.wave, msg.credits, msg.scrap, msg.rockets
            ),
        });
    }
    for msg in core_destroyed.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Error,
            text: format!(
                "WARP CORE BREACHED AT WAVE {} — EVACUATED TO FRONTIER BAY",
                msg.wave_reached
            ),
        });
    }
}

pub(super) fn outpost_toasts_system(
    mut placed: MessageReader<OutpostStructurePlacedMessage>,
    mut destroyed: MessageReader<OutpostStructureDestroyedMessage>,
    mut raids: MessageReader<OutpostRaidStartedMessage>,
    mut liberated: MessageReader<SectorLiberatedMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    for msg in placed.read() {
        let stats = structure_stats(msg.kind);
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text: format!("Deployed {}", stats.display_name),
        });
    }
    for msg in destroyed.read() {
        let stats = structure_stats(msg.kind);
        toasts.write(UiToastMessage {
            kind: ToastKind::Error,
            text: format!("OUTPOST STRUCTURE DESTROYED: {}", stats.display_name),
        });
    }
    for _ in raids.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Error,
            text: "WARNING: ALIEN RAID INCOMING ON OUTPOST!".to_string(),
        });
    }
    for msg in liberated.read() {
        let sec_name = sector_definition(msg.sector).name.to_uppercase();
        let text = if msg.is_replay {
            format!(
                "{sec_name} COUNTER-OFFENSIVE REPELLED! +{} C / +{} Scrap / +{} Ore",
                msg.credits, msg.scrap, msg.ore
            )
        } else {
            format!(
                "SECTOR LIBERATED: {sec_name}! +50 SUPPLY CAP & RAIDS SUPPRESSED (+{} C)",
                msg.credits
            )
        };
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text,
        });
    }
}
