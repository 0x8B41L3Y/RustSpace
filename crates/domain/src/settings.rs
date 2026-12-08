//! Pure display, scaling, and performance settings model (zero Bevy dependencies).

use serde::{Deserialize, Serialize};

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
    pub master_enabled: bool,
    pub master_volume: f32,
    pub weapons_sfx: bool,
    pub explosions_sfx: bool,
    pub abilities_sfx: bool,
    pub loot_and_warp_sfx: bool,
    pub damage_alerts_sfx: bool,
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

const fn default_true() -> bool {
    true
}

/// Safe, non-destructive display, scaling, performance, and audio preferences.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub ui_scale: f32,
    pub camera_zoom: f32,
    pub fps_limit: FpsLimit,
    pub bloom_preset: BloomPreset,
    pub screen_shake: bool,
    pub show_fps_overlay: bool,
    #[serde(default = "default_true")]
    pub show_damage_numbers: bool,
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
            audio: self.audio.sanitized(),
        }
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
}
