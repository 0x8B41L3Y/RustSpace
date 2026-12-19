//! Pure graphics preset and per-effect visual quality settings (zero Bevy dependencies).

use serde::{Deserialize, Serialize};

use super::BloomPreset;

/// High-level graphics quality preset bundling HDR bloom and granular visual effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GraphicsPreset {
    Quality,
    #[default]
    Balanced,
    Performance,
}

pub const ALL_GRAPHICS_PRESETS: [GraphicsPreset; 3] = [
    GraphicsPreset::Quality,
    GraphicsPreset::Balanced,
    GraphicsPreset::Performance,
];

impl GraphicsPreset {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quality => "Quality",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
        }
    }

    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Quality => {
                "Maximum vector eye-candy: High HDR bloom, animated nebula & hex shields, full trails, and 100% VFX."
            }
            Self::Balanced => {
                "Recommended mix: Normal bloom, simplified nebula, capital hex shields, short trails, and 60% VFX."
            }
            Self::Performance => {
                "Built for weaker PCs & huge 200-ship battles: Bloom/shaders/trails off and 25% VFX."
            }
        }
    }

    /// Returns the paired [`BloomPreset`] stored on `DisplaySettings::bloom_preset`.
    #[must_use]
    pub const fn default_bloom_preset(self) -> BloomPreset {
        match self {
            Self::Quality => BloomPreset::High,
            Self::Balanced => BloomPreset::Normal,
            Self::Performance => BloomPreset::Off,
        }
    }
}

/// Sector backdrop nebula and parallax detail level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackdropQuality {
    Off,
    #[default]
    Simplified,
    Full,
}

pub const ALL_BACKDROP_QUALITIES: [BackdropQuality; 3] = [
    BackdropQuality::Off,
    BackdropQuality::Simplified,
    BackdropQuality::Full,
];

impl BackdropQuality {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Simplified => "Simplified",
            Self::Full => "Full",
        }
    }
}

/// Hexagonal shield shader coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ShieldShaderMode {
    Off,
    #[default]
    CapitalsAndPlayer,
    All,
}

pub const ALL_SHIELD_SHADER_MODES: [ShieldShaderMode; 3] = [
    ShieldShaderMode::Off,
    ShieldShaderMode::CapitalsAndPlayer,
    ShieldShaderMode::All,
];

impl ShieldShaderMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::CapitalsAndPlayer => "Capitals",
            Self::All => "All Units",
        }
    }
}

/// Engine exhaust ribbon trail detail level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RibbonQuality {
    Off,
    #[default]
    Short,
    Full,
}

pub const ALL_RIBBON_QUALITIES: [RibbonQuality; 3] = [
    RibbonQuality::Off,
    RibbonQuality::Short,
    RibbonQuality::Full,
];

impl RibbonQuality {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Short => "Short",
            Self::Full => "Full",
        }
    }
}

/// Additive light-pool glow coverage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LightPoolMode {
    Off,
    #[default]
    ImpactsOnly,
    All,
}

pub const ALL_LIGHT_POOL_MODES: [LightPoolMode; 3] = [
    LightPoolMode::Off,
    LightPoolMode::ImpactsOnly,
    LightPoolMode::All,
];

impl LightPoolMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::ImpactsOnly => "Impacts",
            Self::All => "All",
        }
    }
}

/// Scaling factor applied to active VFX particle and debris budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VfxDensity {
    Low,
    #[default]
    Medium,
    Full,
}

pub const ALL_VFX_DENSITIES: [VfxDensity; 3] =
    [VfxDensity::Low, VfxDensity::Medium, VfxDensity::Full];

impl VfxDensity {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "25%",
            Self::Medium => "60%",
            Self::Full => "100%",
        }
    }

    #[must_use]
    pub const fn scale(self) -> f32 {
        match self {
            Self::Full => 1.0,
            Self::Medium => 0.60,
            Self::Low => 0.25,
        }
    }

    /// Scales `base_cap` by [`Self::scale`], returning `0` when `base_cap == 0` and at least `1` otherwise.
    #[must_use]
    pub fn scaled_cap(self, base_cap: usize) -> usize {
        if base_cap == 0 {
            0
        } else {
            ((base_cap as f32) * self.scale()).round().max(1.0) as usize
        }
    }
}

/// Per-effect visual settings stored on `DisplaySettings`.
///
/// Bloom intensity remains owned by `DisplaySettings::bloom_preset` as the single source of truth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsSettings {
    pub backdrop_quality: BackdropQuality,
    pub shield_shaders: ShieldShaderMode,
    pub engine_ribbons: RibbonQuality,
    pub light_pools: LightPoolMode,
    #[serde(default = "super::default_true")]
    pub articulated_parts: bool,
    pub vfx_density: VfxDensity,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self::from_preset(GraphicsPreset::Balanced)
    }
}

impl GraphicsSettings {
    /// Returns the exact per-effect configuration for `preset`.
    #[must_use]
    pub const fn from_preset(preset: GraphicsPreset) -> Self {
        match preset {
            GraphicsPreset::Quality => Self {
                backdrop_quality: BackdropQuality::Full,
                shield_shaders: ShieldShaderMode::All,
                engine_ribbons: RibbonQuality::Full,
                light_pools: LightPoolMode::All,
                articulated_parts: true,
                vfx_density: VfxDensity::Full,
            },
            GraphicsPreset::Balanced => Self {
                backdrop_quality: BackdropQuality::Simplified,
                shield_shaders: ShieldShaderMode::CapitalsAndPlayer,
                engine_ribbons: RibbonQuality::Short,
                light_pools: LightPoolMode::ImpactsOnly,
                articulated_parts: true,
                vfx_density: VfxDensity::Medium,
            },
            GraphicsPreset::Performance => Self {
                backdrop_quality: BackdropQuality::Off,
                shield_shaders: ShieldShaderMode::Off,
                engine_ribbons: RibbonQuality::Off,
                light_pools: LightPoolMode::Off,
                articulated_parts: false,
                vfx_density: VfxDensity::Low,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{AudioSettings, DisplaySettings, FpsLimit, HudSettings, MinimapSize};

    #[test]
    fn all_presets_apply_sync_bloom_and_round_trip_active_preset() {
        for preset in ALL_GRAPHICS_PRESETS {
            let mut settings = DisplaySettings::default();
            assert!(!settings.graphics_preset_chosen);

            settings.apply_graphics_preset(preset);
            assert!(settings.graphics_preset_chosen);
            assert_eq!(settings.bloom_preset, preset.default_bloom_preset());
            assert_eq!(settings.graphics, GraphicsSettings::from_preset(preset));
            assert_eq!(settings.active_graphics_preset(), Some(preset));
            assert_eq!(settings.sanitized().active_graphics_preset(), Some(preset));
        }

        // Verify labels and summaries are populated for every preset and effect option.
        for preset in ALL_GRAPHICS_PRESETS {
            assert!(!preset.label().is_empty());
            assert!(!preset.summary().is_empty());
        }
        assert_eq!(GraphicsPreset::Quality.label(), "Quality");
        assert_eq!(GraphicsPreset::Balanced.label(), "Balanced");
        assert_eq!(GraphicsPreset::Performance.label(), "Performance");
        assert_eq!(
            ALL_BACKDROP_QUALITIES.map(BackdropQuality::label),
            ["Off", "Simplified", "Full"]
        );
        assert_eq!(
            ALL_SHIELD_SHADER_MODES.map(ShieldShaderMode::label),
            ["Off", "Capitals", "All Units"]
        );
        assert_eq!(
            ALL_RIBBON_QUALITIES.map(RibbonQuality::label),
            ["Off", "Short", "Full"]
        );
        assert_eq!(
            ALL_LIGHT_POOL_MODES.map(LightPoolMode::label),
            ["Off", "Impacts", "All"]
        );
        assert_eq!(
            ALL_VFX_DENSITIES.map(VfxDensity::label),
            ["25%", "60%", "100%"]
        );
    }

    #[test]
    fn tweaking_bloom_or_any_graphics_field_returns_custom_none() {
        let mut base = DisplaySettings::default();
        base.apply_graphics_preset(GraphicsPreset::Balanced);
        assert_eq!(
            base.active_graphics_preset(),
            Some(GraphicsPreset::Balanced)
        );

        let mut tweaked = base;
        tweaked.bloom_preset = BloomPreset::Subtle;
        assert_eq!(tweaked.active_graphics_preset(), None);

        let mut tweaked = base;
        tweaked.graphics.backdrop_quality = BackdropQuality::Full;
        assert_eq!(tweaked.active_graphics_preset(), None);

        let mut tweaked = base;
        tweaked.graphics.shield_shaders = ShieldShaderMode::All;
        assert_eq!(tweaked.active_graphics_preset(), None);

        let mut tweaked = base;
        tweaked.graphics.engine_ribbons = RibbonQuality::Full;
        assert_eq!(tweaked.active_graphics_preset(), None);

        let mut tweaked = base;
        tweaked.graphics.light_pools = LightPoolMode::All;
        assert_eq!(tweaked.active_graphics_preset(), None);

        let mut tweaked = base;
        tweaked.graphics.articulated_parts = false;
        assert_eq!(tweaked.active_graphics_preset(), None);

        let mut tweaked = base;
        tweaked.graphics.vfx_density = VfxDensity::Full;
        assert_eq!(tweaked.active_graphics_preset(), None);
    }

    #[test]
    fn vfx_density_scaled_cap_matches_expected_budgets() {
        assert_eq!(
            (
                VfxDensity::Full.scaled_cap(240),
                VfxDensity::Full.scaled_cap(180)
            ),
            (240, 180)
        );
        assert_eq!(
            (
                VfxDensity::Medium.scaled_cap(240),
                VfxDensity::Medium.scaled_cap(180)
            ),
            (144, 108)
        );
        assert_eq!(
            (
                VfxDensity::Low.scaled_cap(240),
                VfxDensity::Low.scaled_cap(180)
            ),
            (60, 45)
        );
        for density in ALL_VFX_DENSITIES {
            assert_eq!(density.scaled_cap(0), 0);
            assert_eq!(density.scaled_cap(1), 1);
        }
    }

    #[test]
    fn legacy_json_without_graphics_defaults_to_balanced_and_unchosen() {
        let legacy = r#"{"ui_scale": 1.2, "bloom_preset": "High", "show_fps_overlay": true}"#;
        let parsed = serde_json::from_str::<DisplaySettings>(legacy)
            .expect("parse legacy json")
            .sanitized();
        assert!(!parsed.graphics_preset_chosen);
        assert_eq!(
            parsed.graphics,
            GraphicsSettings::from_preset(GraphicsPreset::Balanced)
        );
        assert_eq!(parsed.bloom_preset, BloomPreset::High);
        assert_eq!(parsed.active_graphics_preset(), None);

        // Partial `graphics` object still defaults `articulated_parts` to `true`.
        let partial_graphics = r#"{"graphics": {"backdrop_quality": "Off"}}"#;
        let parsed_partial = serde_json::from_str::<DisplaySettings>(partial_graphics)
            .expect("parse partial graphics json")
            .sanitized();
        assert_eq!(
            parsed_partial.graphics.backdrop_quality,
            BackdropQuality::Off
        );
        assert!(parsed_partial.graphics.articulated_parts);
        assert_eq!(parsed_partial.graphics.vfx_density, VfxDensity::Medium);
    }

    #[test]
    fn custom_display_and_graphics_settings_round_trip_serde_and_sanitized() {
        let custom = DisplaySettings {
            ui_scale: 1.2,
            camera_zoom: 1.1,
            fps_limit: FpsLimit::Cap120,
            bloom_preset: BloomPreset::Subtle,
            screen_shake: false,
            show_fps_overlay: true,
            show_damage_numbers: false,
            show_tooltips: true,
            show_hints: false,
            graphics_preset_chosen: true,
            graphics: GraphicsSettings {
                backdrop_quality: BackdropQuality::Full,
                shield_shaders: ShieldShaderMode::Off,
                engine_ribbons: RibbonQuality::Short,
                light_pools: LightPoolMode::All,
                articulated_parts: false,
                vfx_density: VfxDensity::Low,
            },
            hud: HudSettings {
                minimap_size: MinimapSize::Large,
                show_ship_bars: true,
                show_fleet_strip: false,
                show_mode_pill: true,
                show_controls_button: false,
            },
            audio: AudioSettings {
                master_enabled: true,
                master_volume: 0.5,
                weapons_sfx: true,
                explosions_sfx: false,
                abilities_sfx: true,
                loot_and_warp_sfx: false,
                damage_alerts_sfx: true,
                ui_sfx: false,
            },
        };
        assert_eq!(custom.active_graphics_preset(), None);

        let json = serde_json::to_string(&custom).expect("serialize custom settings");
        let parsed: DisplaySettings =
            serde_json::from_str(&json).expect("deserialize custom settings");
        assert_eq!(parsed.sanitized(), custom);
        assert_eq!(parsed.sanitized().active_graphics_preset(), None);
    }
}
