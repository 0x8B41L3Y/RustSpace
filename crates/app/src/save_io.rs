//! Local save-file persistence, atomic auto-save, startup auto-load with corrupt backup,
//! timestamped export snapshots, and validated import scanning (`./saves/`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use domain::save::{SaveData, decode_and_validate_save, encode_save};
use sim::{
    AmmoStock, LoadSaveDataMessage, PlayerLoadout, PlayerProgression, ResetProgressMessage,
    SectorChangedMessage, ShipHullChangedMessage, SimPaused, SimUpdateSet,
    extract_save_data_from_world,
};

use crate::AppSet;
use crate::audio::UiSoundEvent;
use crate::camera::{CameraShake, LiveCameraState};
use crate::input::{ControlMode, FleetSelection};
use crate::settings::AppSettings;
use crate::shaders::{HexShieldAssets, HexShieldMaterial};
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{ActiveModal, HudAlertFeed, HudAnimationState, MinimapPanState, UiState};

pub const SAVES_DIR: &str = "saves";
pub const AUTOSAVE_PATH: &str = "saves/autosave.json";
pub const AUTOSAVE_CORRUPT_BACKUP_PATH: &str = "saves/autosave.corrupt.json";
const AUTOSAVE_INTERVAL_SECS: f32 = 60.0;

/// Injectable storage root for local save files (defaults to `./saves/`).
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SaveStorageConfig {
    pub saves_dir: PathBuf,
}

impl Default for SaveStorageConfig {
    fn default() -> Self {
        Self {
            saves_dir: PathBuf::from(SAVES_DIR),
        }
    }
}

impl SaveStorageConfig {
    /// Creates a save storage configuration rooted at `saves_dir`.
    #[must_use]
    pub fn new(saves_dir: impl Into<PathBuf>) -> Self {
        Self {
            saves_dir: saves_dir.into(),
        }
    }

    /// Returns `<saves_dir>/autosave.json`.
    #[must_use]
    pub fn autosave_path(&self) -> PathBuf {
        self.saves_dir.join("autosave.json")
    }

    /// Returns `<saves_dir>/autosave.corrupt.json`.
    #[must_use]
    pub fn corrupt_backup_path(&self) -> PathBuf {
        self.saves_dir.join("autosave.corrupt.json")
    }
}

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
        app.init_resource::<SaveStorageConfig>()
            .init_resource::<SaveRuntimeState>()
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
            .add_systems(
                Update,
                autosave_system
                    .after(crate::ui::modals::rebuild_modal_if_dirty)
                    .in_set(AppSet::Ui),
            );
    }
}

/// Returns current UNIX epoch seconds.
#[must_use]
pub fn unix_timestamp_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Ensures the target saves directory exists.
pub fn ensure_saves_dir_at(saves_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(saves_dir)
        .map_err(|e| format!("Failed to create '{}': {e}", saves_dir.display()))
}

/// Ensures the default local `./saves/` directory exists.
pub fn ensure_saves_dir() -> Result<(), String> {
    ensure_saves_dir_at(Path::new(SAVES_DIR))
}

/// Atomically writes a validated [`SaveData`] snapshot to `path` via a `.tmp` sibling and rename.
pub fn write_save_atomic(path: &Path, data: &SaveData) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure_saves_dir_at(parent)?;
    }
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

/// Writes `<saves_dir>/autosave.json` atomically.
pub fn write_autosave_in(saves_dir: &Path, data: &SaveData) -> Result<(), String> {
    write_save_atomic(&saves_dir.join("autosave.json"), data)
}

/// Writes `saves/autosave.json` atomically.
pub fn write_autosave(data: &SaveData) -> Result<(), String> {
    write_autosave_in(Path::new(SAVES_DIR), data)
}

/// Writes `<saves_dir>/export_<unix_timestamp>.json` atomically and returns the path string.
pub fn export_save_snapshot_in(saves_dir: &Path, data: &SaveData) -> Result<String, String> {
    let ts = unix_timestamp_now();
    let filename = format!("export_{ts}.json");
    let full_path = saves_dir.join(&filename);
    write_save_atomic(&full_path, data)?;
    Ok(full_path.to_string_lossy().into_owned())
}

/// Writes `saves/export_<unix_timestamp>.json` atomically and returns the relative path string.
pub fn export_save_snapshot(data: &SaveData) -> Result<String, String> {
    export_save_snapshot_in(Path::new(SAVES_DIR), data)
}

/// Reads and strictly validates a save file from disk without ever panicking.
pub fn load_and_validate_from_path(path: &Path) -> Result<SaveData, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("Could not read file: {e}"))?;
    decode_and_validate_save(&raw).map_err(|e| e.to_string())
}

/// Scans `saves_dir` for `.json` files (excluding `*.corrupt.json`), sorted with `autosave.json`
/// first and remaining exports newest-first.
#[must_use]
pub fn list_save_files_in(saves_dir: &Path) -> Vec<SaveFileEntry> {
    let Ok(entries) = fs::read_dir(saves_dir) else {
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

/// Scans the default `./saves/` directory for `.json` files (excluding `*.corrupt.json`).
#[must_use]
pub fn list_save_files() -> Vec<SaveFileEntry> {
    list_save_files_in(Path::new(SAVES_DIR))
}

fn startup_autoload_system(
    storage: Res<SaveStorageConfig>,
    mut save_state: ResMut<SaveRuntimeState>,
    mut load_msgs: MessageWriter<LoadSaveDataMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    let _ = ensure_saves_dir_at(&storage.saves_dir);
    save_state.cached_save_files = list_save_files_in(&storage.saves_dir);

    let autosave = storage.autosave_path();
    if !autosave.exists() {
        return;
    }

    match load_and_validate_from_path(&autosave) {
        Ok(data) => {
            save_state.suppress_next_autosave = true;
            load_msgs.write(LoadSaveDataMessage { data });
            toasts.write(UiToastMessage {
                kind: ToastKind::Info,
                text: "Save Loaded".to_string(),
            });
        }
        Err(reason) => {
            let backup_path = storage.corrupt_backup_path();
            warn!(
                "Autosave validation failed ({reason}); backing up to {}",
                backup_path.display()
            );
            let _ = fs::rename(&autosave, &backup_path);
            save_state.cached_save_files = list_save_files_in(&storage.saves_dir);
            toasts.write(UiToastMessage {
                kind: ToastKind::Error,
                text: format!("Corrupt autosave backed up: {reason}"),
            });
        }
    }
}

type AutosaveState = SystemState<(
    Res<'static, Time>,
    Res<'static, SimPaused>,
    Res<'static, UiState>,
    Res<'static, PlayerProgression>,
    Res<'static, PlayerLoadout>,
    Res<'static, AmmoStock>,
    MessageReader<'static, 'static, SectorChangedMessage>,
    MessageReader<'static, 'static, ShipHullChangedMessage>,
)>;

fn push_toast(world: &mut World, kind: ToastKind, text: String) {
    world.write_message(UiToastMessage { kind, text });
}

fn push_ui_sound(world: &mut World, event: UiSoundEvent) {
    world.write_message(event);
}

pub fn clear_transient_client_state(world: &mut World) {
    world.resource_mut::<HudAlertFeed>().clear();
    *world.resource_mut::<FleetSelection>() = FleetSelection::default();
    world.resource_mut::<UiState>().clear_transient_state();
    *world.resource_mut::<ControlMode>() = ControlMode::Pilot;
    world.resource_mut::<MinimapPanState>().cancel();
    *world.resource_mut::<HudAnimationState>() = HudAnimationState::default();
    let camera_zoom = world.resource::<AppSettings>().camera_zoom;
    *world.resource_mut::<LiveCameraState>() = LiveCameraState::from_pilot_zoom(camera_zoom);
    if let Some(mut shake) = world.get_resource_mut::<CameraShake>() {
        shake.intensity = 0.0;
    }
    if world.contains_resource::<HexShieldAssets>() {
        world.resource_scope::<HexShieldAssets, _>(|world, mut shield_assets| {
            if let Some(mut mats) = world.get_resource_mut::<Assets<HexShieldMaterial>>() {
                shield_assets.clear_all_flares(&mut mats);
            }
        });
    }
}

fn handle_save_ui_commands_system(
    world: &mut World,
    command_reader: &mut SystemState<MessageReader<SaveUiCommand>>,
) {
    let cmds: Vec<SaveUiCommand> = {
        let Ok(mut reader) = command_reader.get_mut(world) else {
            return;
        };
        reader.read().cloned().collect()
    };
    if cmds.is_empty() {
        return;
    }

    let snapshot = extract_save_data_from_world(world);
    let saves_dir = world.resource::<SaveStorageConfig>().saves_dir.clone();

    for cmd in cmds {
        match cmd {
            SaveUiCommand::SaveNow => {
                if let Some(ref data) = snapshot {
                    match write_autosave_in(&saves_dir, data) {
                        Ok(()) => {
                            {
                                let mut save_state = world.resource_mut::<SaveRuntimeState>();
                                save_state.autosave_timer = 0.0;
                                save_state.cached_save_files = list_save_files_in(&saves_dir);
                            }
                            world.resource_mut::<UiState>().modal_dirty = true;
                            push_toast(world, ToastKind::Success, "Game Saved".to_string());
                            push_ui_sound(world, UiSoundEvent::Success);
                        }
                        Err(err) => {
                            push_toast(world, ToastKind::Error, format!("Save Failed: {err}"));
                            push_ui_sound(world, UiSoundEvent::Error);
                        }
                    }
                }
            }
            SaveUiCommand::ExportSave => {
                if let Some(ref data) = snapshot {
                    match export_save_snapshot_in(&saves_dir, data) {
                        Ok(path) => {
                            {
                                let mut save_state = world.resource_mut::<SaveRuntimeState>();
                                save_state.cached_save_files = list_save_files_in(&saves_dir);
                            }
                            world.resource_mut::<UiState>().modal_dirty = true;
                            push_toast(world, ToastKind::Success, format!("Exported: {path}"));
                            push_ui_sound(world, UiSoundEvent::Success);
                        }
                        Err(err) => {
                            push_toast(world, ToastKind::Error, format!("Export Failed: {err}"));
                            push_ui_sound(world, UiSoundEvent::Error);
                        }
                    }
                }
            }
            SaveUiCommand::ImportFile(filename) => {
                let path = saves_dir.join(&filename);
                match load_and_validate_from_path(&path) {
                    Ok(data) => {
                        {
                            let mut save_state = world.resource_mut::<SaveRuntimeState>();
                            save_state.suppress_next_autosave = true;
                            save_state.reset_confirm_armed = false;
                        }
                        clear_transient_client_state(world);
                        world.write_message(LoadSaveDataMessage { data });
                        push_toast(world, ToastKind::Info, format!("Imported: {filename}"));
                        push_ui_sound(world, UiSoundEvent::Success);
                    }
                    Err(err) => {
                        push_toast(world, ToastKind::Error, format!("Import Rejected: {err}"));
                        push_ui_sound(world, UiSoundEvent::Error);
                    }
                }
            }
            SaveUiCommand::RefreshList => {
                world.resource_mut::<SaveRuntimeState>().cached_save_files =
                    list_save_files_in(&saves_dir);
                world.resource_mut::<UiState>().modal_dirty = true;
            }
            SaveUiCommand::ConfirmResetProgress => {
                {
                    let mut save_state = world.resource_mut::<SaveRuntimeState>();
                    save_state.reset_confirm_armed = false;
                    save_state.autosave_after_reset = true;
                    save_state.suppress_next_autosave = false;
                }
                clear_transient_client_state(world);
                world.write_message(ResetProgressMessage);
                push_toast(
                    world,
                    ToastKind::Warning,
                    "Progress Reset — Starting Fresh in Frontier Bay".to_string(),
                );
            }
        }
    }
}

fn autosave_system(world: &mut World, autosave_state: &mut AutosaveState) {
    let (delta_secs, paused, active_modal, modal_resources_changed, sector_changed, hull_changed) = {
        let Ok((
            time,
            paused,
            ui_state,
            progression,
            loadout,
            ammo,
            mut sector_msgs,
            mut hull_msgs,
        )) = autosave_state.get_mut(world)
        else {
            return;
        };
        (
            time.delta_secs(),
            paused.0,
            ui_state.active_modal,
            progression.is_changed() || loadout.is_changed() || ammo.is_changed(),
            sector_msgs.read().count() > 0,
            hull_msgs.read().count() > 0,
        )
    };

    {
        let mut save_state = world.resource_mut::<SaveRuntimeState>();
        if matches!(active_modal, ActiveModal::Shop | ActiveModal::Hangar)
            && modal_resources_changed
        {
            save_state.modal_had_changes = true;
        }
        let closed_shop_or_hangar_with_changes = matches!(
            save_state.prev_modal,
            ActiveModal::Shop | ActiveModal::Hangar
        ) && active_modal == ActiveModal::None
            && save_state.modal_had_changes;
        if active_modal != ActiveModal::Settings && save_state.reset_confirm_armed {
            save_state.reset_confirm_armed = false;
        }
        save_state.prev_modal = active_modal;

        if save_state.suppress_next_autosave {
            save_state.suppress_next_autosave = false;
            save_state.modal_had_changes = false;
            return;
        }
        if !paused {
            save_state.autosave_timer += delta_secs;
        }
        let periodic_due = !paused && save_state.autosave_timer >= AUTOSAVE_INTERVAL_SECS;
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
    }

    if let Some(data) = extract_save_data_from_world(world) {
        let saves_dir = world.resource::<SaveStorageConfig>().saves_dir.clone();
        if let Err(err) = write_autosave_in(&saves_dir, &data) {
            warn!("Auto-save failed: {err}");
        } else {
            world.resource_mut::<SaveRuntimeState>().cached_save_files =
                list_save_files_in(&saves_dir);
        }
    }
}
