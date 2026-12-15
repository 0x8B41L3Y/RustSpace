//! Local save-file persistence, atomic auto-save, startup auto-load with corrupt backup,
//! timestamped export snapshots, and validated import scanning (`./saves/`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::FleetAssignment;
use domain::save::{SaveData, SavedFleetUnit, decode_and_validate_save, encode_save};
use sim::{
    ActiveSector, Alien, AmmoStock, ConquestState, DefenseTurret, DefenseWaveState,
    EmpireReserveState, FleetCommandState, FleetTransitRegistry, FleetUnit, Health,
    LoadSaveDataMessage, MiningHub, OutpostFactory, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, RaiderTarget, ResetProgressMessage, SaveSnapshotInput,
    SectorChangedMessage, SectorRaidState, SectorRegistry, Shield, ShipHullChangedMessage,
    SimClockTimers, SimPaused, SimUpdateSet, collect_offscreen_raids_for_save,
    collect_sector_outposts_for_save, extract_save_data,
};

use crate::AppSet;
use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::input::{ControlMode, FleetSelection};
use crate::settings::AppSettings;
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{ActiveModal, HudAlertFeed, HudAnimationState, MinimapPanState, UiState};

pub const SAVES_DIR: &str = "saves";
pub const AUTOSAVE_PATH: &str = "saves/autosave.json";
pub const AUTOSAVE_CORRUPT_BACKUP_PATH: &str = "saves/autosave.corrupt.json";
const AUTOSAVE_INTERVAL_SECS: f32 = 60.0;

/// Metadata for a single importable `.json` file discovered in `./saves/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFileEntry {
    pub filename: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_unix: u64,
}

/// Runtime state tracking auto-save timers, modal dirtiness, cached file listings, and reset confirmation.
#[derive(Resource, Default)]
pub struct SaveRuntimeState {
    pub autosave_timer: f32,
    pub suppress_next_autosave: bool,
    pub autosave_after_reset: bool,
    pub modal_had_changes: bool,
    pub prev_modal: ActiveModal,
    pub cached_save_files: Vec<SaveFileEntry>,
    pub reset_confirm_armed: bool,
}

/// Commands dispatched from the Settings `SAVE / DATA` tab to `SavePersistencePlugin`.
#[derive(Message, Debug, Clone)]
pub enum SaveUiCommand {
    SaveNow,
    ExportSave,
    ImportFile(String),
    RefreshList,
    ConfirmResetProgress,
}

/// Plugin managing startup auto-load, atomic auto-save triggers, and manual Save/Export/Import/Reset.
pub struct SavePersistencePlugin;

impl Plugin for SavePersistencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SaveRuntimeState>()
            .add_message::<SaveUiCommand>()
            .add_systems(
                Startup,
                startup_autoload_system.after(sim::systems::spawn_initial_world),
            )
            .add_systems(
                Update,
                handle_save_ui_commands_system
                    .after(AppSet::Input)
                    .after(sim::systems::process_outpost_commands_system)
                    .before(sim::systems::save_load_system)
                    .in_set(SimUpdateSet),
            )
            .add_systems(Update, autosave_system.in_set(AppSet::Ui));
    }
}

/// Returns current UNIX epoch seconds.
#[must_use]
pub fn unix_timestamp_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Ensures the local `./saves/` directory exists.
pub fn ensure_saves_dir() -> Result<(), String> {
    fs::create_dir_all(SAVES_DIR).map_err(|e| format!("Failed to create '{SAVES_DIR}/': {e}"))
}

/// Atomically writes a validated [`SaveData`] snapshot to `path` via a `.tmp` sibling and rename.
pub fn write_save_atomic(path: &Path, data: &SaveData) -> Result<(), String> {
    ensure_saves_dir()?;
    let json = encode_save(data, unix_timestamp_now())?;

    let mut tmp_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "save.json".to_string());
    tmp_name.push_str(".tmp");
    let tmp_path = path.with_file_name(tmp_name);

    fs::write(&tmp_path, json).map_err(|e| format!("Failed to write temp save: {e}"))?;
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed to finalize save file: {e}")
    })
}

/// Writes `saves/autosave.json` atomically.
pub fn write_autosave(data: &SaveData) -> Result<(), String> {
    write_save_atomic(Path::new(AUTOSAVE_PATH), data)
}

/// Writes `saves/export_<unix_timestamp>.json` atomically and returns the relative path string.
pub fn export_save_snapshot(data: &SaveData) -> Result<String, String> {
    let ts = unix_timestamp_now();
    let rel_path = format!("{SAVES_DIR}/export_{ts}.json");
    write_save_atomic(Path::new(&rel_path), data)?;
    Ok(rel_path)
}

/// Reads and strictly validates a save file from disk without ever panicking.
pub fn load_and_validate_from_path(path: &Path) -> Result<SaveData, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Could not read file: {e}"))?;
    decode_and_validate_save(&raw).map_err(|e| e.to_string())
}

/// Scans `./saves/` for `.json` files (excluding `*.corrupt.json`), sorted with `autosave.json`
/// first and remaining exports newest-first.
#[must_use]
pub fn list_save_files() -> Vec<SaveFileEntry> {
    let Ok(entries) = fs::read_dir(SAVES_DIR) else {
        return Vec::new();
    };

    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(filename) = path.file_name().and_then(|n| n.to_str()).map(String::from) else {
            continue;
        };
        if !filename.ends_with(".json") || filename.ends_with(".corrupt.json") {
            continue;
        }
        let meta = entry.metadata().ok();
        let size_bytes = meta.as_ref().map_or(0, fs::Metadata::len);
        let modified_unix = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());

        files.push(SaveFileEntry {
            filename,
            path,
            size_bytes,
            modified_unix,
        });
    }

    files.sort_by(|a, b| {
        let a_auto = a.filename == "autosave.json";
        let b_auto = b.filename == "autosave.json";
        b_auto
            .cmp(&a_auto)
            .then_with(|| b.modified_unix.cmp(&a.modified_unix))
            .then_with(|| b.filename.cmp(&a.filename))
    });
    files
}

fn startup_autoload_system(
    mut save_state: ResMut<SaveRuntimeState>,
    mut load_msgs: MessageWriter<LoadSaveDataMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    let _ = ensure_saves_dir();
    save_state.cached_save_files = list_save_files();

    let autosave = Path::new(AUTOSAVE_PATH);
    if !autosave.exists() {
        return;
    }

    match load_and_validate_from_path(autosave) {
        Ok(data) => {
            save_state.suppress_next_autosave = true;
            load_msgs.write(LoadSaveDataMessage { data });
            toasts.write(UiToastMessage {
                kind: ToastKind::Info,
                text: "Save Loaded".to_string(),
            });
        }
        Err(reason) => {
            warn!(
                "Autosave validation failed ({reason}); backing up to {AUTOSAVE_CORRUPT_BACKUP_PATH}"
            );
            let _ = fs::rename(autosave, AUTOSAVE_CORRUPT_BACKUP_PATH);
            save_state.cached_save_files = list_save_files();
            toasts.write(UiToastMessage {
                kind: ToastKind::Error,
                text: format!("Corrupt autosave backed up: {reason}"),
            });
        }
    }
}

type HubSaveQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MiningHub,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (Without<Player>, Without<FleetUnit>),
>;

type TurretSaveQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static DefenseTurret,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (
        Without<Player>,
        Without<FleetUnit>,
        Without<MiningHub>,
        Without<OutpostFactory>,
    ),
>;

type FactorySaveQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static OutpostFactory,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (
        Without<Player>,
        Without<FleetUnit>,
        Without<MiningHub>,
        Without<DefenseTurret>,
    ),
>;

type RaiderSaveQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Alien, &'static RaiderTarget, &'static Health),
    (
        Without<Player>,
        Without<FleetUnit>,
        Without<MiningHub>,
        Without<DefenseTurret>,
        Without<OutpostFactory>,
    ),
>;

#[derive(SystemParam)]
struct SaveSnapshotQueries<'w, 's> {
    active_sector: Res<'w, ActiveSector>,
    progression: Res<'w, PlayerProgression>,
    loadout: Res<'w, PlayerLoadout>,
    ammo: Res<'w, AmmoStock>,
    defense_state: Res<'w, DefenseWaveState>,
    conquest_state: Res<'w, ConquestState>,
    sector_registry: Res<'w, SectorRegistry>,
    clock_timers: Res<'w, SimClockTimers>,
    raid_state: Res<'w, SectorRaidState>,
    transit_registry: Res<'w, FleetTransitRegistry>,
    reserve_state: Res<'w, EmpireReserveState>,
    fleet_state: Res<'w, FleetCommandState>,
    player_input: Res<'w, PlayerInput>,
    player_q: Query<'w, 's, (&'static Position2D, &'static Health, &'static Shield), With<Player>>,
    fleet_q: Query<'w, 's, (&'static FleetUnit, &'static Health, &'static Shield), Without<Player>>,
    hubs_q: HubSaveQuery<'w, 's>,
    turrets_q: TurretSaveQuery<'w, 's>,
    factories_q: FactorySaveQuery<'w, 's>,
    raiders_q: RaiderSaveQuery<'w, 's>,
}

impl SaveSnapshotQueries<'_, '_> {
    fn capture(&self) -> Option<SaveData> {
        let (pos, hp, sh) = self.player_q.single().ok()?;
        let mut fleet_items: Vec<(usize, u64, SavedFleetUnit)> = self
            .fleet_q
            .iter()
            .filter(|(u, fhp, _)| {
                !is_destroyed(fhp.current) && u.assignment == FleetAssignment::FlagshipWing
            })
            .map(|(u, fhp, fsh)| {
                (
                    u.slot_index,
                    u.id,
                    SavedFleetUnit {
                        kind: u.kind,
                        hp: fhp.current.max(0.0),
                        shield: fsh.current.max(0.0),
                    },
                )
            })
            .collect();
        fleet_items.sort_by_key(|(slot, id, _)| (*slot, *id));
        let fleet_units = fleet_items.into_iter().map(|(_, _, s)| s).collect();
        let sector_outposts = collect_sector_outposts_for_save(
            self.active_sector.current,
            self.clock_timers.sim_elapsed_secs,
            &self.sector_registry,
            self.hubs_q.iter(),
            self.turrets_q.iter(),
            self.factories_q.iter(),
            self.fleet_q.iter(),
        );
        let raid_states = self.raid_state.to_saved_raid_states();
        let offscreen_raids = collect_offscreen_raids_for_save(
            self.active_sector.current,
            &self.raid_state,
            &self.conquest_state,
            self.hubs_q.iter().map(|(h, p, hp, _)| (h, p, hp)),
            self.raiders_q.iter(),
        );
        let transit_squads = self.transit_registry.squads.clone();
        Some(extract_save_data(SaveSnapshotInput {
            active_sector: &self.active_sector,
            player_pos: pos.0,
            player_hp: hp,
            player_shield: sh,
            progression: &self.progression,
            loadout: &self.loadout,
            ammo: &self.ammo,
            fleet_units,
            highest_defense_wave: self.defense_state.highest_wave_cleared,
            defense_gate_clears: self.defense_state.defense_gate_clears,
            sector_outposts,
            raid_states,
            transit_squads,
            reserve_pool: self.reserve_state.pool,
            shipyards_globally_paused: self.reserve_state.shipyards_globally_paused,
            default_stance: self.fleet_state.default_stance,
            selected_ammo: self.player_input.selected_ammo,
            offscreen_raids,
            liberated_sectors: self.conquest_state.liberated_sectors.clone(),
        }))
    }
}

#[derive(SystemParam)]
struct ClientResetState<'w> {
    ui_state: ResMut<'w, UiState>,
    alert_feed: ResMut<'w, HudAlertFeed>,
    fleet_selection: ResMut<'w, FleetSelection>,
    control_mode: ResMut<'w, ControlMode>,
    minimap_pan: ResMut<'w, MinimapPanState>,
    hud_anim: ResMut<'w, HudAnimationState>,
    live_cam: ResMut<'w, LiveCameraState>,
    settings: Res<'w, AppSettings>,
}

impl ClientResetState<'_> {
    fn clear_transient_client_state(&mut self) {
        self.alert_feed.clear();
        *self.fleet_selection = FleetSelection::default();
        self.ui_state.clear_transient_state();
        *self.control_mode = ControlMode::Pilot;
        self.minimap_pan.cancel();
        *self.hud_anim = HudAnimationState::default();
        *self.live_cam = LiveCameraState::from_pilot_zoom(self.settings.camera_zoom);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_save_ui_commands_system(
    mut commands_reader: MessageReader<SaveUiCommand>,
    mut save_state: ResMut<SaveRuntimeState>,
    mut client_state: ClientResetState,
    snap_q: SaveSnapshotQueries,
    mut load_msgs: MessageWriter<LoadSaveDataMessage>,
    mut reset_msgs: MessageWriter<ResetProgressMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
    mut ui_sound: MessageWriter<UiSoundEvent>,
) {
    let cmds: Vec<SaveUiCommand> = commands_reader.read().cloned().collect();
    if cmds.is_empty() {
        return;
    }

    let snapshot = snap_q.capture();

    for cmd in cmds {
        match cmd {
            SaveUiCommand::SaveNow => {
                if let Some(ref data) = snapshot {
                    match write_autosave(data) {
                        Ok(()) => {
                            save_state.autosave_timer = 0.0;
                            save_state.cached_save_files = list_save_files();
                            client_state.ui_state.modal_dirty = true;
                            toasts.write(UiToastMessage {
                                kind: ToastKind::Success,
                                text: "Game Saved".to_string(),
                            });
                            ui_sound.write(UiSoundEvent::Success);
                        }
                        Err(err) => {
                            toasts.write(UiToastMessage {
                                kind: ToastKind::Error,
                                text: format!("Save Failed: {err}"),
                            });
                            ui_sound.write(UiSoundEvent::Error);
                        }
                    }
                }
            }
            SaveUiCommand::ExportSave => {
                if let Some(ref data) = snapshot {
                    match export_save_snapshot(data) {
                        Ok(path) => {
                            save_state.cached_save_files = list_save_files();
                            client_state.ui_state.modal_dirty = true;
                            toasts.write(UiToastMessage {
                                kind: ToastKind::Success,
                                text: format!("Exported: {path}"),
                            });
                            ui_sound.write(UiSoundEvent::Success);
                        }
                        Err(err) => {
                            toasts.write(UiToastMessage {
                                kind: ToastKind::Error,
                                text: format!("Export Failed: {err}"),
                            });
                            ui_sound.write(UiSoundEvent::Error);
                        }
                    }
                }
            }
            SaveUiCommand::ImportFile(filename) => {
                let path = Path::new(SAVES_DIR).join(&filename);
                match load_and_validate_from_path(&path) {
                    Ok(data) => {
                        save_state.suppress_next_autosave = true;
                        save_state.reset_confirm_armed = false;
                        client_state.clear_transient_client_state();
                        load_msgs.write(LoadSaveDataMessage { data });
                        toasts.write(UiToastMessage {
                            kind: ToastKind::Info,
                            text: format!("Imported: {filename}"),
                        });
                        ui_sound.write(UiSoundEvent::Success);
                    }
                    Err(err) => {
                        toasts.write(UiToastMessage {
                            kind: ToastKind::Error,
                            text: format!("Import Rejected: {err}"),
                        });
                        ui_sound.write(UiSoundEvent::Error);
                    }
                }
            }
            SaveUiCommand::RefreshList => {
                save_state.cached_save_files = list_save_files();
                client_state.ui_state.modal_dirty = true;
            }
            SaveUiCommand::ConfirmResetProgress => {
                save_state.reset_confirm_armed = false;
                save_state.autosave_after_reset = true;
                save_state.suppress_next_autosave = false;
                client_state.clear_transient_client_state();
                reset_msgs.write(ResetProgressMessage);
                toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: "Progress Reset — Starting Fresh in Frontier Bay".to_string(),
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn autosave_system(
    time: Res<Time>,
    paused: Res<SimPaused>,
    ui_state: Res<UiState>,
    mut save_state: ResMut<SaveRuntimeState>,
    snap_q: SaveSnapshotQueries,
    mut sector_msgs: MessageReader<SectorChangedMessage>,
    mut hull_msgs: MessageReader<ShipHullChangedMessage>,
) {
    let sector_changed = sector_msgs.read().next().is_some();
    let hull_changed = hull_msgs.read().next().is_some();

    // Track whether Shop or Hangar made changes while open
    if matches!(
        ui_state.active_modal,
        ActiveModal::Shop | ActiveModal::Hangar
    ) && (snap_q.progression.is_changed()
        || snap_q.loadout.is_changed()
        || snap_q.ammo.is_changed())
    {
        save_state.modal_had_changes = true;
    }

    let closed_shop_or_hangar_with_changes = matches!(
        save_state.prev_modal,
        ActiveModal::Shop | ActiveModal::Hangar
    ) && ui_state.active_modal == ActiveModal::None
        && save_state.modal_had_changes;

    if ui_state.active_modal != ActiveModal::Settings && save_state.reset_confirm_armed {
        save_state.reset_confirm_armed = false;
    }
    save_state.prev_modal = ui_state.active_modal;

    // Suppress redundant write on the frame a save was just loaded
    if save_state.suppress_next_autosave {
        save_state.suppress_next_autosave = false;
        save_state.modal_had_changes = false;
        return;
    }

    // Periodic 60s timer only advances while actively playing
    if !paused.0 {
        save_state.autosave_timer += time.delta_secs();
    }

    let periodic_due = !paused.0 && save_state.autosave_timer >= AUTOSAVE_INTERVAL_SECS;
    let should_save = save_state.autosave_after_reset
        || sector_changed
        || hull_changed
        || closed_shop_or_hangar_with_changes
        || periodic_due;

    if !should_save {
        return;
    }

    save_state.autosave_after_reset = false;
    save_state.modal_had_changes = false;
    save_state.autosave_timer = 0.0;

    if let Some(data) = snap_q.capture() {
        if let Err(err) = write_autosave(&data) {
            warn!("Auto-save failed: {err}");
        } else {
            save_state.cached_save_files = list_save_files();
        }
    }
}
