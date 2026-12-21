//! Safe display, scaling, bloom, VSync/FPS cap, persistence, and live FPS overlay pill.

use std::fs;
use std::time::{Duration, Instant};

use bevy::camera::ScalingMode;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::picking::Pickable;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::{PresentMode, PrimaryWindow};
use domain::settings::{BloomPreset, DisplaySettings, FpsLimit};

use crate::AppSet;
use crate::camera::LiveCameraState;

const SETTINGS_FILE_PATH: &str = "spacegame_settings.json";
pub const CAMERA_VIEWPORT_HEIGHT: f32 = 900.0;

/// Live display, scaling, and performance settings resource.
#[derive(Resource, Debug, Clone, Deref, DerefMut)]
pub struct AppSettings(pub DisplaySettings);

#[derive(Component)]
struct FpsOverlayRoot;

#[derive(Component)]
struct FpsOverlayText;

/// Loads `spacegame_settings.json` from disk, falling back silently to defaults and sanitizing.
#[must_use]
pub fn load_settings() -> DisplaySettings {
    fs::read_to_string(SETTINGS_FILE_PATH)
        .ok()
        .and_then(|raw| serde_json::from_str::<DisplaySettings>(&raw).ok())
        .map_or_else(DisplaySettings::default, DisplaySettings::sanitized)
}

/// Persists sanitized settings to `spacegame_settings.json`.
pub fn save_settings(settings: &DisplaySettings) {
    let clean = settings.sanitized();
    if let Ok(json) = serde_json::to_string_pretty(&clean)
        && let Err(err) = fs::write(SETTINGS_FILE_PATH, json)
    {
        warn!("Failed to write {SETTINGS_FILE_PATH}: {err}");
    }
}

/// Maps a `FpsLimit` mode to a safe `PresentMode`.
#[must_use]
pub const fn present_mode_for(limit: FpsLimit) -> PresentMode {
    match limit {
        FpsLimit::Vsync => PresentMode::AutoVsync,
        FpsLimit::Cap30
        | FpsLimit::Cap60
        | FpsLimit::Cap90
        | FpsLimit::Cap120
        | FpsLimit::Uncapped => PresentMode::AutoNoVsync,
    }
}

/// Builds a `Bloom` component for the given preset, or `None` when disabled.
#[must_use]
pub fn bloom_for_preset(preset: BloomPreset) -> Option<Bloom> {
    preset.intensity().map(|intensity| Bloom {
        intensity,
        ..Bloom::NATURAL
    })
}

pub struct DisplaySettingsPlugin {
    pub initial: DisplaySettings,
}

impl Plugin for DisplaySettingsPlugin {
    fn build(&self, app: &mut App) {
        let initial = self.initial.sanitized();
        app.insert_resource(AppSettings(initial))
            .insert_resource(UiScale(initial.ui_scale))
            .add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, spawn_fps_overlay_pill)
            .add_systems(
                Update,
                sync_camera_zoom_from_settings_system
                    .before(crate::camera::handle_camera_zoom_and_pan_system)
                    .in_set(AppSet::Camera),
            )
            .add_systems(
                Update,
                (
                    apply_display_settings_system,
                    persist_settings_on_change_system,
                    update_fps_overlay_system,
                )
                    .chain()
                    .after(crate::ui::modals::rebuild_modal_if_dirty)
                    .in_set(AppSet::Ui),
            )
            .add_systems(Last, frame_pacer_system);
    }
}

fn spawn_fps_overlay_pill(mut commands: Commands, settings: Res<AppSettings>) {
    commands
        .spawn((
            FpsOverlayRoot,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(306.0),
                top: Val::Px(12.0),
                display: if settings.show_fps_overlay {
                    Display::Flex
                } else {
                    Display::None
                },
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.04, 0.06, 0.11, 0.88)),
            BorderColor::all(Color::srgba(0.15, 0.85, 1.0, 0.65)),
            GlobalZIndex(15),
        ))
        .with_children(|pill| {
            pill.spawn((
                FpsOverlayText,
                Pickable::IGNORE,
                Text::new("-- FPS • --.- ms"),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));
        });
}

fn sync_camera_zoom_from_settings_system(
    settings: Res<AppSettings>,
    mut live_cam: ResMut<LiveCameraState>,
    mut last_setting_zoom: Local<f32>,
) {
    let clean_zoom = settings.0.sanitized().camera_zoom;
    if *last_setting_zoom == 0.0 {
        *last_setting_zoom = clean_zoom;
        return;
    }
    if settings.is_changed() && (clean_zoom - *last_setting_zoom).abs() > 1e-4 {
        *last_setting_zoom = clean_zoom;
        live_cam.pilot_zoom = clean_zoom;
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_display_settings_system(
    mut commands: Commands,
    settings: Res<AppSettings>,
    mut ui_scale: ResMut<UiScale>,
    mut window_q: Query<&mut Window, With<PrimaryWindow>>,
    mut camera_q: Query<(Entity, &mut Projection, Option<&mut Bloom>), With<Camera2d>>,
    mut fps_root_q: Query<&mut Node, With<FpsOverlayRoot>>,
) {
    if !settings.is_changed() {
        return;
    }

    let clean = settings.0.sanitized();

    // Live UI scaling
    if (ui_scale.0 - clean.ui_scale).abs() > f32::EPSILON {
        ui_scale.0 = clean.ui_scale;
    }

    // Window PresentMode (VSync vs NoVsync)
    if let Ok(mut window) = window_q.single_mut() {
        let desired_mode = present_mode_for(clean.fps_limit);
        if window.present_mode != desired_mode {
            window.present_mode = desired_mode;
        }
    }

    // Camera viewport scaling mode + HDR Bloom preset (ortho.scale is smoothly driven by LiveCameraState)
    if let Ok((cam_entity, mut projection, bloom_opt)) = camera_q.single_mut() {
        if let Projection::Orthographic(ref mut ortho) = *projection {
            ortho.scaling_mode = ScalingMode::FixedVertical {
                viewport_height: CAMERA_VIEWPORT_HEIGHT,
            };
        }

        match bloom_for_preset(clean.bloom_preset) {
            Some(desired_bloom) => {
                if let Some(mut existing) = bloom_opt {
                    existing.intensity = desired_bloom.intensity;
                } else {
                    commands.entity(cam_entity).insert(desired_bloom);
                }
            }
            None => {
                if bloom_opt.is_some() {
                    commands.entity(cam_entity).remove::<Bloom>();
                }
            }
        }
    }

    // FPS overlay visibility
    if let Ok(mut node) = fps_root_q.single_mut() {
        node.display = if clean.show_fps_overlay {
            Display::Flex
        } else {
            Display::None
        };
    }
}

fn persist_settings_on_change_system(settings: Res<AppSettings>) {
    if settings.is_changed() && !settings.is_added() {
        save_settings(&settings.0);
    }
}

fn update_fps_overlay_system(
    time: Res<Time>,
    settings: Res<AppSettings>,
    diagnostics: Res<DiagnosticsStore>,
    mut refresh_timer: Local<f32>,
    mut text_q: Query<&mut Text, With<FpsOverlayText>>,
) {
    if !settings.show_fps_overlay {
        return;
    }

    *refresh_timer += time.delta_secs();
    if *refresh_timer < 0.2 {
        return;
    }
    *refresh_timer = 0.0;

    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(|d| d.smoothed());
    let frame_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(|d| d.smoothed());

    if let Ok(mut text) = text_q.single_mut() {
        text.0 = match (fps, frame_ms) {
            (Some(f), Some(ms)) => format!("{f:.0} FPS • {ms:.1} ms"),
            (Some(f), None) => format!("{f:.0} FPS"),
            _ => "-- FPS • --.- ms".to_string(),
        };
    }
}

fn frame_pacer_system(settings: Res<AppSettings>, mut last_frame: Local<Option<Instant>>) {
    let Some(target_fps) = settings.fps_limit.target_fps() else {
        *last_frame = Some(Instant::now());
        return;
    };

    let target_duration = Duration::from_secs_f64(1.0 / f64::from(target_fps));
    let now = Instant::now();
    if let Some(prev) = *last_frame {
        let elapsed = now.saturating_duration_since(prev);
        if elapsed < target_duration {
            std::thread::sleep(target_duration - elapsed);
        }
    }
    *last_frame = Some(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::settings::GraphicsPreset;

    #[test]
    fn graphics_preset_maps_bloom_component_as_expected() {
        let mut settings = DisplaySettings::default();

        settings.apply_graphics_preset(GraphicsPreset::Quality);
        assert_eq!(settings.bloom_preset, BloomPreset::High);
        let quality_bloom = bloom_for_preset(settings.bloom_preset).expect("Quality enables bloom");
        assert!((quality_bloom.intensity - 0.28).abs() < 1e-5);

        settings.apply_graphics_preset(GraphicsPreset::Balanced);
        assert_eq!(settings.bloom_preset, BloomPreset::Normal);
        let balanced_bloom =
            bloom_for_preset(settings.bloom_preset).expect("Balanced enables bloom");
        assert!((balanced_bloom.intensity - 0.15).abs() < 1e-5);

        settings.apply_graphics_preset(GraphicsPreset::Performance);
        assert_eq!(settings.bloom_preset, BloomPreset::Off);
        assert!(bloom_for_preset(settings.bloom_preset).is_none());
    }

    #[test]
    fn sync_camera_zoom_preserves_live_zoom_on_unrelated_setting_edits() {
        let mut app = App::new();
        let initial = DisplaySettings::default();
        app.insert_resource(AppSettings(initial))
            .insert_resource(LiveCameraState::from_pilot_zoom(initial.camera_zoom))
            .add_systems(Update, sync_camera_zoom_from_settings_system);

        // First run initializes last_setting_zoom without clobbering live zoom.
        app.update();
        app.world_mut().resource_mut::<LiveCameraState>().pilot_zoom = 1.42;

        // Unrelated setting changes (tooltips, minimap size) must preserve live zoom.
        {
            let mut settings = app.world_mut().resource_mut::<AppSettings>();
            settings.show_tooltips = !settings.show_tooltips;
            settings.hud.minimap_size = domain::settings::MinimapSize::Large;
        }
        app.update();
        assert!(
            (app.world().resource::<LiveCameraState>().pilot_zoom - 1.42).abs() < 1e-4,
            "unrelated AppSettings edit must not reset live mouse-wheel zoom"
        );

        // Explicitly changing camera_zoom in settings must update live_cam.pilot_zoom.
        app.world_mut().resource_mut::<AppSettings>().camera_zoom = 1.25;
        app.update();
        assert!(
            (app.world().resource::<LiveCameraState>().pilot_zoom - 1.25).abs() < 1e-4,
            "explicit camera_zoom setting change must propagate to live camera"
        );
    }
}
