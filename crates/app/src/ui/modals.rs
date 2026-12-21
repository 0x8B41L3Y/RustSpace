//! Modal lifecycle (`rebuild_modal_if_dirty`), modal pause sync, hotkeys, hover audio,
//! and wave/outpost toast relays.
//!
//! Defers `FleetRosterEntry` collection & sorting strictly to Shop/Hangar rebuilds and tracks
//! `EmpireOverviewCache::revision` to avoid redundant per-frame allocations and modal respawns.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::Button as UiButton;
use domain::combat::is_destroyed;
use domain::fleet::FleetAssignment;
use domain::industry::structure_stats;
use domain::quests::UiMilestoneKind;
use domain::sector::sector_definition;
use sim::{
    AmmoStock, ConquestState, DefenseCoreDestroyedMessage, DefenseGateVictoryMessage, DefensePhase,
    DefenseWaveClearedMessage, DefenseWaveStartedMessage, DefenseWaveState, EmpireOverviewCache,
    EmpireReserveState, FleetTransitRegistry, FleetUnit, Health, LastHitTime,
    OutpostRaidStartedMessage, OutpostStructureDestroyedMessage, OutpostStructurePlacedMessage,
    Player, PlayerLoadout, PlayerProgression, Position2D, QuestState, SectorLiberatedMessage,
    SectorRegistry, Shield, SimPaused, StrongholdCore, UiMilestoneMessage, WorldConfig,
};

use crate::audio::UiSoundEvent;
use crate::save_io::{SAVES_DIR, SaveRuntimeState, SaveStorageConfig, list_save_files_in};
use crate::settings::AppSettings;

use super::theme::UiButtonStyle;
use super::toast::{ToastKind, UiToastMessage};
use super::{
    ActiveModal, EmpireTab, FleetRosterEntry, ModalRoot, UiState, dev_bar, empire_modal, hangar,
    hud, quests_modal, settings_modal, shop, victory_modal,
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
                let mastery_pct =
                    (domain::defense::GALAXY_GATE_MASTERY_BONUS * 100.0).round() as u32;
                format!(
                    "GALAXY DEFENSE GATE CLEARED! PERMANENT MASTERY UNLOCKED (+{mastery_pct}% TURRET/FLEET)!"
                )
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

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct HotkeySaveState<'w> {
    save_state: ResMut<'w, SaveRuntimeState>,
    save_storage: Option<Res<'w, SaveStorageConfig>>,
}

pub(super) fn handle_ui_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<AppSettings>,
    mut ui_state: ResMut<UiState>,
    mut save: HotkeySaveState,
    mut controls_q: Query<&mut Node, (With<hud::ControlsPanel>, Without<dev_bar::DevBarPanel>)>,
    mut dev_q: Query<&mut Node, (With<dev_bar::DevBarPanel>, Without<hud::ControlsPanel>)>,
    mut milestone_msgs: MessageWriter<UiMilestoneMessage>,
) {
    // Modal Guard: mandatory choice modals require an explicit button selection.
    if !ui_state.active_modal.is_mandatory_choice() {
        if keys.just_pressed(KeyCode::Escape) && ui_state.active_modal != ActiveModal::None {
            ui_state.active_modal = ActiveModal::None;
            save.save_state.reset_confirm_armed = false;
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyB) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Shop {
                ActiveModal::None
            } else {
                milestone_msgs.write(UiMilestoneMessage(UiMilestoneKind::ShopOpened));
                ActiveModal::Shop
            };
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyI) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Hangar {
                ActiveModal::None
            } else {
                milestone_msgs.write(UiMilestoneMessage(UiMilestoneKind::HangarOpened));
                ActiveModal::Hangar
            };
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyO) || keys.just_pressed(KeyCode::F10) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Settings {
                ActiveModal::None
            } else {
                let saves_dir = save
                    .save_storage
                    .as_deref()
                    .map_or(std::path::Path::new(SAVES_DIR), |cfg| {
                        cfg.saves_dir.as_path()
                    });
                save.save_state.cached_save_files = list_save_files_in(saves_dir);
                ActiveModal::Settings
            };
            save.save_state.reset_confirm_armed = false;
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyM) || keys.just_pressed(KeyCode::F2) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Empire {
                ActiveModal::None
            } else {
                milestone_msgs.write(UiMilestoneMessage(UiMilestoneKind::EmpireDashboardOpened));
                ActiveModal::Empire
            };
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::KeyL) {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Quests {
                ActiveModal::None
            } else {
                ActiveModal::Quests
            };
            ui_state.modal_dirty = true;
        }

        if keys.just_pressed(KeyCode::Backquote) {
            ui_state.show_dev_bar = !ui_state.show_dev_bar;
        }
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

type HoverSoundQuery<'w, 's> = Query<
    'w,
    's,
    (Ref<'static, Hovered>, &'static UiButtonStyle),
    (Changed<Hovered>, With<UiButton>),
>;

/// Emits a soft UI hover tick only on the newly-hovered rising edge of enabled buttons.
pub(super) fn play_ui_hover_sound_system(
    hovered_q: HoverSoundQuery,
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
pub(crate) struct ModalRebuildTracker {
    last_wing_count: usize,
    last_empire_revision: u64,
    last_transit_sig: (usize, u64),
    last_quest_data: Option<domain::quests::QuestStateData>,
}

/// Computes a quantized 1.0s signature of in-flight transit squads so the Empire Outposts tab
/// refreshes countdowns cleanly at 1 Hz instead of rebuilding at 60 Hz.
pub(super) fn quantized_transit_signature(registry: &FleetTransitRegistry) -> (usize, u64) {
    let mut acc: u64 = 0xcbf2_9ce4_8422_2325;
    for s in &registry.squads {
        let secs_bucket = s.remaining_secs.ceil().max(0.0) as u64;
        acc = acc
            .wrapping_mul(0x0000_0100_0000_01b3)
            .wrapping_add(s.id ^ (secs_bucket << 16));
    }
    (registry.squads.len(), acc)
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ModalRebuildResources<'w> {
    active_sector: Res<'w, sim::ActiveSector>,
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
    quest_state: Res<'w, QuestState>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ModalRebuildQueries<'w, 's> {
    player_q: Query<'w, 's, (&'static Position2D, &'static LastHitTime), With<Player>>,
    fleet_q: Query<'w, 's, (&'static FleetUnit, &'static Health, &'static Shield)>,
    hubs_q: Query<'w, 's, &'static Health, With<sim::MiningHub>>,
    sh_cores_q: Query<'w, 's, (&'static StrongholdCore, &'static Health)>,
    existing_modal_q: Query<'w, 's, Entity, With<ModalRoot>>,
}

pub(crate) fn rebuild_modal_if_dirty(
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    res: ModalRebuildResources,
    q: ModalRebuildQueries,
    mut tracker: Local<ModalRebuildTracker>,
) {
    let ModalRebuildQueries {
        player_q,
        fleet_q,
        hubs_q,
        sh_cores_q,
        existing_modal_q,
    } = q;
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
            let transit_sig = if ui_state.empire_tab == EmpireTab::Outposts {
                quantized_transit_signature(&res.transit_registry)
            } else {
                tracker.last_transit_sig
            };
            let transit_changed = ui_state.empire_tab == EmpireTab::Outposts
                && transit_sig != tracker.last_transit_sig;
            if rev_changed
                || transit_changed
                || res.reserve_state.is_changed()
                || res.sector_registry.is_changed()
                || res.defense_state.is_changed()
                || res.conquest_state.is_changed()
            {
                tracker.last_empire_revision = res.empire_cache.revision;
                tracker.last_transit_sig = transit_sig;
                ui_state.modal_dirty = true;
            }
        }
        ActiveModal::Quests => {
            if tracker.last_quest_data.as_ref() != Some(&res.quest_state.data) {
                tracker.last_quest_data = Some(res.quest_state.data.clone());
                ui_state.modal_dirty = true;
            }
        }
        ActiveModal::DefenseVictory | ActiveModal::GraphicsFirstBoot => {}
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

            let can_switch_modulator =
                super::player_can_swap_loadout(player_q.single().ok(), &res.config, &res.sim_time);

            if active_modal == ActiveModal::Shop {
                let live_fleet_count = fleet_q
                    .iter()
                    .filter(|(_, hp, _)| !is_destroyed(hp.current))
                    .count();
                let live_hub_count = hubs_q.iter().filter(|hp| !is_destroyed(hp.current)).count();
                let live_supply = super::compute_live_empire_supply(
                    res.active_sector.current,
                    live_fleet_count,
                    live_hub_count,
                    &res.sector_registry,
                    &res.transit_registry,
                    &res.reserve_state,
                    &res.conquest_state,
                );
                shop::spawn_shop_modal(
                    &mut commands,
                    &shop::ShopModalData {
                        active_tab: ui_state.shop_tab,
                        progression: &res.progression,
                        loadout: &res.loadout,
                        ammo: &res.ammo,
                        fleet_roster: &roster,
                        live_supply,
                        can_switch_modulator,
                    },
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
            tracker.last_transit_sig = quantized_transit_signature(&res.transit_registry);
            let live_siege_sector = sh_cores_q
                .iter()
                .find(|(_, hp)| !is_destroyed(hp.current))
                .map(|(core, _)| core.sector);
            empire_modal::spawn_empire_modal(
                &mut commands,
                &empire_modal::EmpireModalData {
                    ui_state: &ui_state,
                    cache: &res.empire_cache,
                    transit: &res.transit_registry,
                    reserve_state: &res.reserve_state,
                    sector_registry: &res.sector_registry,
                    defense_state: &res.defense_state,
                    conquest_state: &res.conquest_state,
                    live_siege_sector,
                },
            );
        }
        ActiveModal::Quests => {
            tracker.last_quest_data = Some(res.quest_state.data.clone());
            quests_modal::spawn_quests_modal(&mut commands, &ui_state, &res.quest_state.data);
        }
        ActiveModal::DefenseVictory => {
            if let Some(summary) = ui_state.defense_victory_summary {
                victory_modal::spawn_defense_victory_modal(&mut commands, &summary);
            }
        }
        ActiveModal::GraphicsFirstBoot => {
            settings_modal::spawn_first_boot_graphics_modal(&mut commands);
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
            let supply_bonus = domain::fleet::SUPPLY_CAP_PER_STRONGHOLD;
            format!(
                "SECTOR LIBERATED: {sec_name}! +{supply_bonus} SUPPLY CAP & RAIDS SUPPRESSED (+{} C)",
                msg.credits
            )
        };
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::fleet::TransitSquad;
    use domain::sector::SectorId;

    #[test]
    fn quantized_transit_signature_is_stable_within_one_second_bucket() {
        let mut reg = FleetTransitRegistry::default();
        reg.squads.push(TransitSquad {
            id: 7,
            from_sector: SectorId::FrontierBay,
            to_sector: SectorId::AmberBelt,
            target_hub_id: Some(1),
            units: Vec::new(),
            remaining_secs: 4.8,
            total_secs: 8.0,
        });
        let sig_a = quantized_transit_signature(&reg);
        reg.squads[0].remaining_secs = 4.2;
        let sig_b = quantized_transit_signature(&reg);
        assert_eq!(
            sig_a, sig_b,
            "sub-second ticks must not trigger modal rebuild"
        );

        reg.squads[0].remaining_secs = 3.9;
        let sig_c = quantized_transit_signature(&reg);
        assert_ne!(
            sig_a, sig_c,
            "crossing 1s boundary must update countdown display"
        );
    }

    #[test]
    fn active_modal_mandatory_choice_flags_only_blocking_modals() {
        assert!(ActiveModal::GraphicsFirstBoot.is_mandatory_choice());
        assert!(ActiveModal::DefenseVictory.is_mandatory_choice());
        for modal in [
            ActiveModal::None,
            ActiveModal::Shop,
            ActiveModal::Hangar,
            ActiveModal::Settings,
            ActiveModal::Empire,
            ActiveModal::Quests,
        ] {
            assert!(!modal.is_mandatory_choice(), "{modal:?} must be closable");
        }
    }
}
