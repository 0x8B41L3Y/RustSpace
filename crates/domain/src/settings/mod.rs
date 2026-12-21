//! Pure display, HUD, minimap, scaling, and performance settings model (zero Bevy dependencies).

use serde::{Deserialize, Serialize};

use crate::models::{Rect, Vec2D, WorldBounds};

mod graphics;

pub use graphics::*;

pub const UI_SCALE_MIN: f32 = 0.80;
pub const UI_SCALE_MAX: f32 = 1.50;
pub const UI_SCALE_STEP: f32 = 0.10;
pub const UI_SCALE_DEFAULT: f32 = 1.0;
pub const UI_SCALE_PRESETS: [f32; 8] = [0.80, 0.90, 1.0, 1.10, 1.20, 1.30, 1.40, 1.50];

pub const CAMERA_ZOOM_MIN: f32 = 0.65;
pub const CAMERA_ZOOM_MAX: f32 = 1.6;
pub const CAMERA_ZOOM_DEFAULT: f32 = 1.0;
pub const CAMERA_ZOOM_PRESETS: [f32; 4] = [0.75, 1.0, 1.25, 1.5];

pub const MASTER_VOLUME_MIN: f32 = 0.0;
pub const MASTER_VOLUME_MAX: f32 = 1.0;
pub const MASTER_VOLUME_DEFAULT: f32 = 0.65;
pub const MASTER_VOLUME_PRESETS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// Safe frame rate pacing / VSync preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FpsLimit {
    #[default]
    Vsync,
    Cap30,
    Cap60,
    Cap90,
    Cap120,
    Uncapped,
}

impl FpsLimit {
    /// Returns the explicit target frame rate in FPS for capped modes, or `None` for VSync/Uncapped.
    #[must_use]
    pub const fn target_fps(self) -> Option<u32> {
        match self {
            Self::Cap30 => Some(30),
            Self::Cap60 => Some(60),
            Self::Cap90 => Some(90),
            Self::Cap120 => Some(120),
            Self::Vsync | Self::Uncapped => None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Vsync => "VSync",
            Self::Cap30 => "30",
            Self::Cap60 => "60",
            Self::Cap90 => "90",
            Self::Cap120 => "120",
            Self::Uncapped => "Uncapped",
        }
    }
}

/// HDR Bloom intensity preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BloomPreset {
    Off,
    Subtle,
    #[default]
    Normal,
    High,
}

impl BloomPreset {
    /// Returns the bloom intensity value, or `None` when bloom is disabled.
    #[must_use]
    pub const fn intensity(self) -> Option<f32> {
        match self {
            Self::Off => None,
            Self::Subtle => Some(0.08),
            Self::Normal => Some(0.15),
            Self::High => Some(0.28),
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Subtle => "Subtle",
            Self::Normal => "Normal",
            Self::High => "High",
        }
    }
}

/// Granular procedural audio volume and per-category ON/OFF preferences.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    #[serde(default = "default_true")]
    pub master_enabled: bool,
    pub master_volume: f32,
    #[serde(default = "default_true")]
    pub weapons_sfx: bool,
    #[serde(default = "default_true")]
    pub explosions_sfx: bool,
    #[serde(default = "default_true")]
    pub abilities_sfx: bool,
    #[serde(default = "default_true")]
    pub loot_and_warp_sfx: bool,
    #[serde(default = "default_true")]
    pub damage_alerts_sfx: bool,
    #[serde(default = "default_true")]
    pub ui_sfx: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master_enabled: true,
            master_volume: MASTER_VOLUME_DEFAULT,
            weapons_sfx: true,
            explosions_sfx: true,
            abilities_sfx: true,
            loot_and_warp_sfx: true,
            damage_alerts_sfx: true,
            ui_sfx: true,
        }
    }
}

impl AudioSettings {
    /// Clamps `master_volume` into `[0.0, 1.0]` and replaces `NaN`/infinite values with the default.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let master_volume = if self.master_volume.is_finite() {
            self.master_volume
                .clamp(MASTER_VOLUME_MIN, MASTER_VOLUME_MAX)
        } else {
            MASTER_VOLUME_DEFAULT
        };
        Self {
            master_volume,
            ..self
        }
    }
}

/// Minimap dimensions preset (strict 2:1 sector aspect ratio).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MinimapSize {
    Small,
    #[default]
    Normal,
    Large,
    Xl,
}

pub const ALL_MINIMAP_SIZES: [MinimapSize; 4] = [
    MinimapSize::Small,
    MinimapSize::Normal,
    MinimapSize::Large,
    MinimapSize::Xl,
];

impl MinimapSize {
    /// Returns `(width_px, height_px)` in logical UI pixels (2:1 aspect ratio).
    #[must_use]
    pub const fn dimensions(self) -> (f32, f32) {
        match self {
            Self::Small => (160.0, 80.0),
            Self::Normal => (220.0, 110.0),
            Self::Large => (300.0, 150.0),
            Self::Xl => (380.0, 190.0),
        }
    }

    #[must_use]
    pub const fn width(self) -> f32 {
        self.dimensions().0
    }

    #[must_use]
    pub const fn height(self) -> f32 {
        self.dimensions().1
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "Small",
            Self::Normal => "Normal",
            Self::Large => "Large",
            Self::Xl => "XL",
        }
    }

    /// Steps one size smaller, clamping at [`MinimapSize::Small`].
    #[must_use]
    pub const fn smaller(self) -> Self {
        match self {
            Self::Small | Self::Normal => Self::Small,
            Self::Large => Self::Normal,
            Self::Xl => Self::Large,
        }
    }

    /// Steps one size larger, clamping at [`MinimapSize::Xl`].
    #[must_use]
    pub const fn larger(self) -> Self {
        match self {
            Self::Small => Self::Normal,
            Self::Normal => Self::Large,
            Self::Large | Self::Xl => Self::Xl,
        }
    }

    #[must_use]
    pub const fn can_shrink(self) -> bool {
        !matches!(self, Self::Small)
    }

    #[must_use]
    pub const fn can_grow(self) -> bool {
        !matches!(self, Self::Xl)
    }

    /// Slight blip size scale factor so blips remain legible on Large/XL without looking oversized.
    #[must_use]
    pub const fn blip_scale(self) -> f32 {
        match self {
            Self::Small => 0.90,
            Self::Normal => 1.0,
            Self::Large => 1.15,
            Self::Xl => 1.30,
        }
    }

    /// Bottom offset (in logical UI pixels) for inspector cards stacked directly above the minimap.
    #[must_use]
    pub const fn inspector_bottom_offset(self) -> f32 {
        12.0 + self.height() + 12.0
    }
}

/// HUD layout and optional panel visibility preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HudSettings {
    pub minimap_size: MinimapSize,
    #[serde(default = "default_true")]
    pub show_ship_bars: bool,
    #[serde(default = "default_true")]
    pub show_fleet_strip: bool,
    #[serde(default = "default_true")]
    pub show_mode_pill: bool,
    #[serde(default = "default_true")]
    pub show_controls_button: bool,
}

impl Default for HudSettings {
    fn default() -> Self {
        Self {
            minimap_size: MinimapSize::Normal,
            show_ship_bars: true,
            show_fleet_strip: true,
            show_mode_pill: true,
            show_controls_button: true,
        }
    }
}

/// Maps a world position into minimap-local `(left_px, bottom_px)` coordinates, clamped to `[0..map_w, 0..map_h]`.
#[must_use]
pub fn world_to_minimap(
    world_pos: Vec2D,
    bounds: WorldBounds,
    map_w: f32,
    map_h: f32,
) -> (f32, f32) {
    let world_w = (bounds.max_x - bounds.min_x).max(1.0);
    let world_h = (bounds.max_y - bounds.min_y).max(1.0);
    let nx = ((world_pos.x - bounds.min_x) / world_w).clamp(0.0, 1.0);
    let ny = ((world_pos.y - bounds.min_y) / world_h).clamp(0.0, 1.0);
    (nx * map_w.max(0.0), ny * map_h.max(0.0))
}

/// Maps a world position to centered `(left_px, bottom_px)` coordinates for a minimap blip of `blip_size`,
/// clamped so the blip never clips outside the minimap bounds.
#[must_use]
pub fn world_to_minimap_blip(
    world_pos: Vec2D,
    bounds: WorldBounds,
    map_w: f32,
    map_h: f32,
    blip_size: f32,
) -> (f32, f32) {
    let (x, y) = world_to_minimap(world_pos, bounds, map_w, map_h);
    let max_left = (map_w - blip_size).max(0.0);
    let max_bottom = (map_h - blip_size).max(0.0);
    (
        (x - blip_size * 0.5).clamp(0.0, max_left),
        (y - blip_size * 0.5).clamp(0.0, max_bottom),
    )
}

/// Maps a world-space [`Rect`] (bottom-left origin, `+Y` up) into minimap-local `(left, bottom, width, height)`,
/// clipped cleanly to `[0..map_w, 0..map_h]`.
#[must_use]
pub fn world_rect_to_minimap(
    rect: Rect,
    bounds: WorldBounds,
    map_w: f32,
    map_h: f32,
) -> (f32, f32, f32, f32) {
    let (x0, y0) = world_to_minimap(Vec2D::new(rect.x, rect.y), bounds, map_w, map_h);
    let (x1, y1) = world_to_minimap(
        Vec2D::new(rect.x + rect.width, rect.y + rect.height),
        bounds,
        map_w,
        map_h,
    );
    let left = x0.min(x1);
    let bottom = y0.min(y1);
    let width = (x1 - x0).abs();
    let height = (y1 - y0).abs();
    (left, bottom, width, height)
}

/// Maps a minimap-local `(left_px, bottom_px)` coordinate (bottom-left origin) back to a world [`Vec2D`]
/// clamped to `bounds`.
#[must_use]
pub fn minimap_to_world(
    local_left: f32,
    local_bottom: f32,
    map_w: f32,
    map_h: f32,
    bounds: WorldBounds,
) -> Vec2D {
    let safe_w = map_w.max(1.0);
    let safe_h = map_h.max(1.0);
    let nx = (local_left / safe_w).clamp(0.0, 1.0);
    let ny = (local_bottom / safe_h).clamp(0.0, 1.0);
    Vec2D::new(
        bounds.min_x + nx * (bounds.max_x - bounds.min_x),
        bounds.min_y + ny * (bounds.max_y - bounds.min_y),
    )
}

/// Maps a UI-local `(x_from_left, y_from_top)` coordinate inside the minimap back to a world [`Vec2D`]
/// clamped to `bounds` (`y_from_top = 0` maps to `bounds.max_y`, `y_from_top = map_h` maps to `bounds.min_y`).
#[must_use]
pub fn minimap_top_left_to_world(
    local_x: f32,
    local_y_from_top: f32,
    map_w: f32,
    map_h: f32,
    bounds: WorldBounds,
) -> Vec2D {
    minimap_to_world(local_x, map_h - local_y_from_top, map_w, map_h, bounds)
}

pub(crate) const fn default_true() -> bool {
    true
}

/// Safe, non-destructive display, HUD, scaling, performance, graphics, and audio preferences.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub ui_scale: f32,
    pub camera_zoom: f32,
    pub fps_limit: FpsLimit,
    pub bloom_preset: BloomPreset,
    #[serde(default = "default_true")]
    pub screen_shake: bool,
    pub show_fps_overlay: bool,
    #[serde(default = "default_true")]
    pub show_damage_numbers: bool,
    #[serde(default = "default_true")]
    pub show_tooltips: bool,
    #[serde(default = "default_true")]
    pub show_hints: bool,
    pub graphics_preset_chosen: bool,
    pub graphics: GraphicsSettings,
    pub hud: HudSettings,
    pub audio: AudioSettings,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            ui_scale: UI_SCALE_DEFAULT,
            camera_zoom: CAMERA_ZOOM_DEFAULT,
            fps_limit: FpsLimit::Vsync,
            bloom_preset: BloomPreset::Normal,
            screen_shake: true,
            show_fps_overlay: false,
            show_damage_numbers: true,
            show_tooltips: true,
            show_hints: true,
            graphics_preset_chosen: false,
            graphics: GraphicsSettings::default(),
            hud: HudSettings::default(),
            audio: AudioSettings::default(),
        }
    }
}

impl DisplaySettings {
    /// Clamps out-of-range floats and replaces `NaN`/infinite values with safe defaults.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let ui_scale = if self.ui_scale.is_finite() {
            let clamped = self.ui_scale.clamp(UI_SCALE_MIN, UI_SCALE_MAX);
            ((clamped * 10.0).round() / 10.0).clamp(UI_SCALE_MIN, UI_SCALE_MAX)
        } else {
            UI_SCALE_DEFAULT
        };
        let camera_zoom = if self.camera_zoom.is_finite() {
            self.camera_zoom.clamp(CAMERA_ZOOM_MIN, CAMERA_ZOOM_MAX)
        } else {
            CAMERA_ZOOM_DEFAULT
        };
        Self {
            ui_scale,
            camera_zoom,
            fps_limit: self.fps_limit,
            bloom_preset: self.bloom_preset,
            screen_shake: self.screen_shake,
            show_fps_overlay: self.show_fps_overlay,
            show_damage_numbers: self.show_damage_numbers,
            show_tooltips: self.show_tooltips,
            show_hints: self.show_hints,
            graphics_preset_chosen: self.graphics_preset_chosen,
            graphics: self.graphics,
            hud: self.hud,
            audio: self.audio.sanitized(),
        }
    }

    /// Applies `preset` to `bloom_preset` and `graphics`, marking the initial picker complete.
    pub fn apply_graphics_preset(&mut self, preset: GraphicsPreset) {
        self.bloom_preset = preset.default_bloom_preset();
        self.graphics = GraphicsSettings::from_preset(preset);
        self.graphics_preset_chosen = true;
    }

    /// Returns the matching [`GraphicsPreset`] when bloom and all effects align, or `None` if customized.
    #[must_use]
    pub fn active_graphics_preset(&self) -> Option<GraphicsPreset> {
        ALL_GRAPHICS_PRESETS.into_iter().find(|&preset| {
            self.bloom_preset == preset.default_bloom_preset()
                && self.graphics == GraphicsSettings::from_preset(preset)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_within_bounds() {
        let d = DisplaySettings::default();
        assert_eq!(d.ui_scale, 1.0);
        assert_eq!(d.camera_zoom, 1.0);
        assert_eq!(d.fps_limit, FpsLimit::Vsync);
        assert_eq!(d.bloom_preset, BloomPreset::Normal);
        assert!(d.screen_shake);
        assert!(!d.show_fps_overlay);
        assert!(d.show_damage_numbers);
        assert!(!d.graphics_preset_chosen);
        assert_eq!(
            d.graphics,
            GraphicsSettings::from_preset(GraphicsPreset::Balanced)
        );
        assert_eq!(d.hud, HudSettings::default());
        assert_eq!(d.hud.minimap_size, MinimapSize::Normal);
        assert!(d.hud.show_ship_bars);
        assert!(d.hud.show_fleet_strip);
        assert!(d.hud.show_mode_pill);
        assert!(d.hud.show_controls_button);
        assert!(d.audio.master_enabled);
        assert_eq!(d.audio.master_volume, MASTER_VOLUME_DEFAULT);
        assert!(d.audio.weapons_sfx);
        assert!(d.audio.explosions_sfx);
        assert!(d.audio.abilities_sfx);
        assert!(d.audio.loot_and_warp_sfx);
        assert!(d.audio.damage_alerts_sfx);
        assert!(d.audio.ui_sfx);
        assert_eq!(d.sanitized(), d);
    }

    #[test]
    fn sanitized_clamps_out_of_range_floats() {
        let low = DisplaySettings {
            ui_scale: 0.1,
            camera_zoom: -5.0,
            audio: AudioSettings {
                master_volume: -0.5,
                ..AudioSettings::default()
            },
            ..DisplaySettings::default()
        }
        .sanitized();
        assert_eq!(low.ui_scale, UI_SCALE_MIN);
        assert_eq!(low.camera_zoom, CAMERA_ZOOM_MIN);
        assert_eq!(low.audio.master_volume, MASTER_VOLUME_MIN);

        let high = DisplaySettings {
            ui_scale: 9.5,
            camera_zoom: 12.0,
            audio: AudioSettings {
                master_volume: 3.2,
                ..AudioSettings::default()
            },
            ..DisplaySettings::default()
        }
        .sanitized();
        assert_eq!(high.ui_scale, UI_SCALE_MAX);
        assert_eq!(high.camera_zoom, CAMERA_ZOOM_MAX);
        assert_eq!(high.audio.master_volume, MASTER_VOLUME_MAX);
    }

    #[test]
    fn sanitized_recovers_from_nan_and_infinity() {
        let bad_nan = DisplaySettings {
            ui_scale: f32::NAN,
            camera_zoom: f32::NAN,
            audio: AudioSettings {
                master_volume: f32::NAN,
                ..AudioSettings::default()
            },
            ..DisplaySettings::default()
        }
        .sanitized();
        assert_eq!(bad_nan.ui_scale, UI_SCALE_DEFAULT);
        assert_eq!(bad_nan.camera_zoom, CAMERA_ZOOM_DEFAULT);
        assert_eq!(bad_nan.audio.master_volume, MASTER_VOLUME_DEFAULT);

        let bad_inf = DisplaySettings {
            ui_scale: f32::INFINITY,
            camera_zoom: f32::NEG_INFINITY,
            audio: AudioSettings {
                master_volume: f32::INFINITY,
                ..AudioSettings::default()
            },
            ..DisplaySettings::default()
        }
        .sanitized();
        assert_eq!(bad_inf.ui_scale, UI_SCALE_DEFAULT);
        assert_eq!(bad_inf.camera_zoom, CAMERA_ZOOM_DEFAULT);
        assert_eq!(bad_inf.audio.master_volume, MASTER_VOLUME_DEFAULT);
    }

    #[test]
    fn json_round_trip_and_invalid_value_sanitization() {
        let custom = DisplaySettings {
            ui_scale: 1.5,
            camera_zoom: 1.25,
            fps_limit: FpsLimit::Cap90,
            bloom_preset: BloomPreset::High,
            screen_shake: false,
            show_fps_overlay: true,
            show_damage_numbers: false,
            show_tooltips: true,
            show_hints: true,
            graphics_preset_chosen: true,
            graphics: GraphicsSettings::from_preset(GraphicsPreset::Quality),
            hud: HudSettings {
                minimap_size: MinimapSize::Xl,
                show_ship_bars: false,
                show_fleet_strip: false,
                show_mode_pill: false,
                show_controls_button: false,
            },
            audio: AudioSettings {
                master_enabled: true,
                master_volume: 0.75,
                weapons_sfx: false,
                explosions_sfx: true,
                abilities_sfx: false,
                loot_and_warp_sfx: true,
                damage_alerts_sfx: false,
                ui_sfx: true,
            },
        };
        let json = serde_json::to_string(&custom).expect("serialize settings");
        let parsed: DisplaySettings = serde_json::from_str(&json).expect("deserialize settings");
        assert_eq!(parsed.sanitized(), custom);

        // Legacy / partial JSON without `audio` fills missing fields with defaults,
        // and out-of-range values are clamped.
        let partial_and_oob =
            r#"{"ui_scale": 99.0, "camera_zoom": 0.01, "show_fps_overlay": true}"#;
        let sanitized = serde_json::from_str::<DisplaySettings>(partial_and_oob)
            .expect("parse partial json")
            .sanitized();
        assert_eq!(sanitized.ui_scale, UI_SCALE_MAX);
        assert_eq!(sanitized.camera_zoom, CAMERA_ZOOM_MIN);
        assert_eq!(sanitized.fps_limit, FpsLimit::Vsync);
        assert_eq!(sanitized.bloom_preset, BloomPreset::Normal);
        assert!(sanitized.screen_shake);
        assert!(sanitized.show_fps_overlay);
        assert!(sanitized.show_damage_numbers);
        assert_eq!(sanitized.hud, HudSettings::default());
        assert_eq!(sanitized.audio, AudioSettings::default());

        // Partial `audio` JSON fills missing category toggles with `true` and clamps volume.
        let partial_audio = r#"{"audio": {"master_volume": 4.2, "ui_sfx": false}}"#;
        let sanitized_audio = serde_json::from_str::<DisplaySettings>(partial_audio)
            .expect("parse partial audio json")
            .sanitized();
        assert!(sanitized_audio.audio.master_enabled);
        assert_eq!(sanitized_audio.audio.master_volume, MASTER_VOLUME_MAX);
        assert!(sanitized_audio.audio.weapons_sfx);
        assert!(!sanitized_audio.audio.ui_sfx);
    }

    #[test]
    fn preset_helpers_match_expected_values() {
        assert_eq!(FpsLimit::Vsync.target_fps(), None);
        assert_eq!(FpsLimit::Cap30.target_fps(), Some(30));
        assert_eq!(FpsLimit::Cap60.target_fps(), Some(60));
        assert_eq!(FpsLimit::Cap90.target_fps(), Some(90));
        assert_eq!(FpsLimit::Cap120.target_fps(), Some(120));
        assert_eq!(FpsLimit::Uncapped.target_fps(), None);

        assert_eq!(BloomPreset::Off.intensity(), None);
        assert_eq!(BloomPreset::Subtle.intensity(), Some(0.08));
        assert_eq!(BloomPreset::Normal.intensity(), Some(0.15));
        assert_eq!(BloomPreset::High.intensity(), Some(0.28));
    }

    #[test]
    fn ui_scale_sanitized_clamps_and_snaps_to_10_percent_steps() {
        let low = DisplaySettings {
            ui_scale: 0.75,
            ..DisplaySettings::default()
        }
        .sanitized();
        assert!((low.ui_scale - 0.80).abs() < 1e-5);

        let high = DisplaySettings {
            ui_scale: 1.75,
            ..DisplaySettings::default()
        }
        .sanitized();
        assert!((high.ui_scale - 1.50).abs() < 1e-5);

        let snapped_down = DisplaySettings {
            ui_scale: 1.14,
            ..DisplaySettings::default()
        }
        .sanitized();
        assert!((snapped_down.ui_scale - 1.10).abs() < 1e-5);

        let snapped_up = DisplaySettings {
            ui_scale: 1.26,
            ..DisplaySettings::default()
        }
        .sanitized();
        assert!((snapped_up.ui_scale - 1.30).abs() < 1e-5);
    }

    #[test]
    fn minimap_size_presets_stepping_and_dimensions() {
        assert_eq!(MinimapSize::Small.dimensions(), (160.0, 80.0));
        assert_eq!(MinimapSize::Normal.dimensions(), (220.0, 110.0));
        assert_eq!(MinimapSize::Large.dimensions(), (300.0, 150.0));
        assert_eq!(MinimapSize::Xl.dimensions(), (380.0, 190.0));

        for size in ALL_MINIMAP_SIZES {
            let (w, h) = size.dimensions();
            assert!((w / h - 2.0).abs() < 1e-5, "2:1 aspect ratio for {size:?}");
            assert_eq!(size.inspector_bottom_offset(), 24.0 + h);
        }

        // Stepping clamps cleanly at Small and XL
        assert!(!MinimapSize::Small.can_shrink());
        assert!(MinimapSize::Small.can_grow());
        assert_eq!(MinimapSize::Small.smaller(), MinimapSize::Small);
        assert_eq!(MinimapSize::Small.larger(), MinimapSize::Normal);
        assert_eq!(MinimapSize::Normal.smaller(), MinimapSize::Small);
        assert_eq!(MinimapSize::Normal.larger(), MinimapSize::Large);
        assert_eq!(MinimapSize::Large.smaller(), MinimapSize::Normal);
        assert_eq!(MinimapSize::Large.larger(), MinimapSize::Xl);
        assert_eq!(MinimapSize::Xl.smaller(), MinimapSize::Large);
        assert_eq!(MinimapSize::Xl.larger(), MinimapSize::Xl);
        assert!(MinimapSize::Xl.can_shrink());
        assert!(!MinimapSize::Xl.can_grow());
    }

    #[test]
    fn minimap_coordinate_mapping_round_trips_across_sizes_and_bounds() {
        let bounds_list = [
            WorldBounds::new(0.0, 5000.0, 0.0, 2500.0),
            WorldBounds::new(0.0, 3200.0, 0.0, 2000.0),
            WorldBounds::new(-1000.0, 3000.0, -500.0, 1500.0),
        ];

        for bounds in bounds_list {
            let samples = [
                Vec2D::new(bounds.min_x, bounds.min_y),
                Vec2D::new(bounds.max_x, bounds.max_y),
                Vec2D::new(
                    (bounds.min_x + bounds.max_x) * 0.5,
                    (bounds.min_y + bounds.max_y) * 0.5,
                ),
                Vec2D::new(
                    bounds.min_x + (bounds.max_x - bounds.min_x) * 0.25,
                    bounds.min_y + (bounds.max_y - bounds.min_y) * 0.75,
                ),
            ];

            for size in ALL_MINIMAP_SIZES {
                let (w, h) = size.dimensions();
                for pt in samples {
                    let (mx, my) = world_to_minimap(pt, bounds, w, h);
                    let back = minimap_to_world(mx, my, w, h, bounds);
                    assert!((back.x - pt.x).abs() < 1e-2);
                    assert!((back.y - pt.y).abs() < 1e-2);

                    let top_y = h - my;
                    let back_tl = minimap_top_left_to_world(mx, top_y, w, h, bounds);
                    assert!((back_tl.x - pt.x).abs() < 1e-2);
                    assert!((back_tl.y - pt.y).abs() < 1e-2);
                }

                // Out-of-bounds clicks clamp strictly inside world bounds
                let clamped_min = minimap_top_left_to_world(-50.0, h + 40.0, w, h, bounds);
                assert_eq!(clamped_min, Vec2D::new(bounds.min_x, bounds.min_y));
                let clamped_max = minimap_top_left_to_world(w + 50.0, -40.0, w, h, bounds);
                assert_eq!(clamped_max, Vec2D::new(bounds.max_x, bounds.max_y));

                // Blips stay inside minimap borders
                let (bx, by) = world_to_minimap_blip(
                    Vec2D::new(bounds.max_x, bounds.max_y),
                    bounds,
                    w,
                    h,
                    8.0,
                );
                assert!(bx <= w - 8.0 && bx >= 0.0);
                assert!(by <= h - 8.0 && by >= 0.0);
            }
        }

        // Rect mapping clips partially off-sector viewport boxes cleanly
        let bounds = WorldBounds::new(0.0, 5000.0, 0.0, 2500.0);
        let (l, b, rw, rh) = world_rect_to_minimap(
            Rect::new(-500.0, 2000.0, 1500.0, 1000.0),
            bounds,
            220.0,
            110.0,
        );
        assert!((l - 0.0).abs() < 1e-3);
        assert!((b - 88.0).abs() < 1e-3);
        assert!((rw - 44.0).abs() < 1e-3);
        assert!((rh - 22.0).abs() < 1e-3);
    }

    #[test]
    fn partial_hud_json_falls_back_to_defaults_and_reset_restores_defaults() {
        let partial_hud = r#"{"hud": {"minimap_size": "Large", "show_fleet_strip": false}}"#;
        let parsed = serde_json::from_str::<DisplaySettings>(partial_hud)
            .expect("parse partial hud json")
            .sanitized();
        assert_eq!(parsed.hud.minimap_size, MinimapSize::Large);
        assert!(parsed.hud.show_ship_bars);
        assert!(!parsed.hud.show_fleet_strip);
        assert!(parsed.hud.show_mode_pill);
        assert!(parsed.hud.show_controls_button);

        // Reset defaults restores Normal minimap and all HUD toggles
        let reset = DisplaySettings::default();
        assert_eq!(reset.hud.minimap_size, MinimapSize::Normal);
        assert!(reset.hud.show_ship_bars);
        assert!(reset.hud.show_fleet_strip);
        assert!(reset.hud.show_mode_pill);
        assert!(reset.hud.show_controls_button);
        assert!(!reset.show_fps_overlay);
        assert!(reset.show_damage_numbers);
        assert!(reset.show_tooltips);
        assert!(reset.show_hints);

        // Tooltip and hint toggles default to true when omitted and round-trip cleanly
        let mut custom = DisplaySettings {
            show_tooltips: false,
            show_hints: false,
            ..DisplaySettings::default()
        };
        let json = serde_json::to_string(&custom).expect("serialize settings");
        let round_trip: DisplaySettings =
            serde_json::from_str(&json).expect("deserialize settings");
        assert!(!round_trip.show_tooltips);
        assert!(!round_trip.show_hints);
        custom.show_tooltips = true;
        assert!(custom.sanitized().show_tooltips);
    }

    #[test]
    fn partial_seeded_and_empty_json_preserve_omitted_defaults() {
        let seeded = r#"{"graphics_preset_chosen": true, "fps_limit": "Cap60", "audio": {"master_enabled": false}}"#;
        let parsed = serde_json::from_str::<DisplaySettings>(seeded)
            .expect("parse partial seeded settings json")
            .sanitized();

        assert!(parsed.graphics_preset_chosen);
        assert_eq!(parsed.fps_limit, FpsLimit::Cap60);
        assert_eq!(parsed.ui_scale, UI_SCALE_DEFAULT);
        assert_eq!(parsed.camera_zoom, CAMERA_ZOOM_DEFAULT);
        assert_eq!(parsed.bloom_preset, BloomPreset::Normal);
        assert!(parsed.screen_shake);
        assert!(!parsed.show_fps_overlay);
        assert!(parsed.show_damage_numbers);
        assert!(parsed.show_tooltips);
        assert!(parsed.show_hints);
        assert_eq!(parsed.graphics, GraphicsSettings::default());
        assert_eq!(parsed.hud, HudSettings::default());
        assert!(!parsed.audio.master_enabled);
        assert_eq!(parsed.audio.master_volume, MASTER_VOLUME_DEFAULT);
        assert!(parsed.audio.weapons_sfx);
        assert!(parsed.audio.explosions_sfx);
        assert!(parsed.audio.abilities_sfx);
        assert!(parsed.audio.loot_and_warp_sfx);
        assert!(parsed.audio.damage_alerts_sfx);
        assert!(parsed.audio.ui_sfx);

        let empty = serde_json::from_str::<DisplaySettings>("{}")
            .expect("parse empty json")
            .sanitized();
        assert_eq!(empty, DisplaySettings::default());
    }

    #[test]
    fn sanitized_handles_all_non_finite_float_variants() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let s = DisplaySettings {
                ui_scale: bad,
                camera_zoom: bad,
                audio: AudioSettings {
                    master_volume: bad,
                    ..AudioSettings::default()
                },
                ..DisplaySettings::default()
            }
            .sanitized();
            assert_eq!(s.ui_scale, UI_SCALE_DEFAULT);
            assert_eq!(s.camera_zoom, CAMERA_ZOOM_DEFAULT);
            assert_eq!(s.audio.master_volume, MASTER_VOLUME_DEFAULT);
        }
    }
}
