//! Shared headless Bevy 0.20.1 client test harness with temp-dir save isolation.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use app::AppSet;
use app::audio::UiSoundEvent;
use app::camera::LiveCameraState;
use app::input::{
    ControlMode, FleetSelection, bridge_os_input, tactical_rts_input_system,
    toggle_control_mode_system,
};
use app::save_io::{SavePersistencePlugin, SaveStorageConfig};
use app::settings::AppSettings;
use app::ui::{GameUiPlugin, UiAction, UiButton};
use bevy::camera::NormalizedRenderTarget;
use bevy::picking::backend::HitData;
use bevy::picking::events::{Pointer, PointerClick};
use bevy::picking::hover::Hovered;
use bevy::picking::pointer::{Location, PointerButton, PointerId};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::settings::DisplaySettings;
use sim::{SIM_FIXED_HZ, SimPlugin, SimUpdateSet};

static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

/// RAII temporary directory under `std::env::temp_dir()` removed automatically on drop.
pub struct TempSavesDir {
    path: PathBuf,
}

impl TempSavesDir {
    pub fn new(tag: &str) -> Self {
        let id = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("spacegame_app_test_{tag}_{pid}_{id}"));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create isolated temp saves directory");
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempSavesDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Self-contained headless `crates/app` test world with isolated save storage.
pub struct HeadlessClientHarness {
    pub app: App,
    pub temp_dir: TempSavesDir,
}

impl HeadlessClientHarness {
    /// Builds a headless client app with `graphics_preset_chosen: true` (normal gameplay start).
    pub fn build(tag: &str) -> Self {
        let settings = DisplaySettings {
            graphics_preset_chosen: true,
            ..DisplaySettings::default()
        };
        Self::build_with_settings(tag, settings)
    }

    /// Builds a headless client app with custom `DisplaySettings`.
    pub fn build_with_settings(tag: &str, settings: DisplaySettings) -> Self {
        let temp_dir = TempSavesDir::new(tag);
        let mut app = App::new();

        app.insert_resource(SaveStorageConfig::new(temp_dir.path().to_path_buf()))
            .insert_resource(AppSettings(settings))
            .init_resource::<ControlMode>()
            .init_resource::<FleetSelection>()
            .insert_resource(LiveCameraState::from_pilot_zoom(settings.camera_zoom))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(UiScale(settings.ui_scale))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / SIM_FIXED_HZ,
            )))
            .add_message::<UiSoundEvent>()
            .configure_sets(Update, (AppSet::Input, SimUpdateSet, AppSet::Ui).chain())
            .add_plugins((
                MinimalPlugins,
                SimPlugin,
                SavePersistencePlugin,
                GameUiPlugin,
            ))
            .add_systems(
                Update,
                (
                    toggle_control_mode_system,
                    bridge_os_input,
                    tactical_rts_input_system,
                )
                    .chain()
                    .in_set(AppSet::Input),
            );

        // Prime Startup + Frame 1 Update so HUD & initial world exist.
        app.update();

        Self { app, temp_dir }
    }

    /// Steps the headless app for `frames` updates.
    pub fn step(&mut self, frames: usize) {
        for _ in 0..frames {
            self.app.update();
        }
    }

    /// Simulates a single-frame key tap (`just_pressed` on one update, then released).
    pub fn tap_key(&mut self, key: KeyCode) {
        {
            let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.press(key);
        }
        self.app.update();
        {
            let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(key);
            keys.clear();
        }
        self.app.update();
    }

    /// Triggers a real Bevy 0.20 `PointerClick` event on an existing entity.
    pub fn click_entity(&mut self, entity: Entity) {
        let click = PointerClick {
            entity,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 1600,
                        height: 900,
                    },
                    position: Vec2::ZERO,
                },
            ),
            button: PointerButton::Primary,
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: Duration::from_millis(16),
            count: 1,
        };
        self.app.world_mut().trigger(click);
    }

    /// Spawns a `UiButton` entity carrying `action`, dispatches a real `PointerClick`
    /// through the `handle_ui_button_clicks` observer, and returns the button entity.
    pub fn click_action(&mut self, action: UiAction) -> Entity {
        let entity = self
            .app
            .world_mut()
            .spawn((UiButton, Hovered::default(), action))
            .id();
        self.click_entity(entity);
        entity
    }

    /// Returns the number of queued messages of type `M` currently in the message buffer.
    pub fn message_count<M: Message>(&self) -> usize {
        self.app
            .world()
            .get_resource::<Messages<M>>()
            .map_or(0, |msgs| {
                let mut cursor = msgs.get_cursor();
                cursor.read(msgs).count()
            })
    }

    /// Clears all buffered messages of type `M` so subsequent clicks can assert fresh emissions.
    pub fn clear_messages<M: Message>(&mut self) {
        if let Some(mut msgs) = self.app.world_mut().get_resource_mut::<Messages<M>>() {
            msgs.clear();
        }
    }
}
