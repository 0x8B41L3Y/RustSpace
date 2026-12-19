//! `GRAPHICS` tab builder for the Settings modal.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use domain::settings::{
    ALL_BACKDROP_QUALITIES, ALL_GRAPHICS_PRESETS, ALL_LIGHT_POOL_MODES, ALL_RIBBON_QUALITIES,
    ALL_SHIELD_SHADER_MODES, ALL_VFX_DENSITIES, BloomPreset, DisplaySettings, GraphicsPreset,
};

use super::super::{UiAction, UiScrollable};
use super::{spawn_on_off_row, spawn_preset_pill, spawn_setting_row, spawn_settings_footer};

pub(super) fn spawn_graphics_tab(root: &mut ChildSpawnerCommands, settings: &DisplaySettings) {
    let active_preset = settings.active_graphics_preset();
    let preset_title = format!(
        "Graphics Preset ({})",
        active_preset.map_or("Custom", GraphicsPreset::label)
    );
    let gfx = settings.graphics;

    root.spawn((
        UiScrollable,
        Hovered::default(),
        Node {
            width: Val::Percent(100.0),
            max_height: Val::Px(500.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ))
    .with_children(|list| {
        // Row 1: Graphics Preset
        spawn_setting_row(
            list,
            &preset_title,
            "Quickly switches HDR bloom and all visual effects together.",
            |pills| {
                for preset in ALL_GRAPHICS_PRESETS {
                    spawn_preset_pill(
                        pills,
                        preset.label(),
                        active_preset == Some(preset),
                        UiAction::ApplyGraphicsPreset(preset),
                    );
                }
            },
        );

        // Row 2: HDR Bloom
        spawn_setting_row(
            list,
            "HDR Bloom",
            "Controls neon glow intensity around ships, beams, and explosions.",
            |pills| {
                for preset in [
                    BloomPreset::Off,
                    BloomPreset::Subtle,
                    BloomPreset::Normal,
                    BloomPreset::High,
                ] {
                    spawn_preset_pill(
                        pills,
                        preset.label(),
                        settings.bloom_preset == preset,
                        UiAction::SetBloomPreset(preset),
                    );
                }
            },
        );

        // Row 3: Backdrop Shaders
        spawn_setting_row(
            list,
            "Backdrop Shaders",
            "Procedural nebula clouds, dust haze, and sector warp backdrops.",
            |pills| {
                for quality in ALL_BACKDROP_QUALITIES {
                    spawn_preset_pill(
                        pills,
                        quality.label(),
                        gfx.backdrop_quality == quality,
                        UiAction::SetBackdropQuality(quality),
                    );
                }
            },
        );

        // Row 4: Animated Hex Shields
        spawn_setting_row(
            list,
            "Animated Hex Shields",
            "Translucent Fresnel hex-grid energy fields on shielded ships.",
            |pills| {
                for mode in ALL_SHIELD_SHADER_MODES {
                    spawn_preset_pill(
                        pills,
                        mode.label(),
                        gfx.shield_shaders == mode,
                        UiAction::SetShieldShaderMode(mode),
                    );
                }
            },
        );

        // Row 5: Engine & Rocket Ribbons
        spawn_setting_row(
            list,
            "Engine & Rocket Ribbons",
            "Smooth tapering vector contrails behind ships and homing rockets.",
            |pills| {
                for quality in ALL_RIBBON_QUALITIES {
                    spawn_preset_pill(
                        pills,
                        quality.label(),
                        gfx.engine_ribbons == quality,
                        UiAction::SetRibbonQuality(quality),
                    );
                }
            },
        );

        // Row 6: Additive Light Pools
        spawn_setting_row(
            list,
            "Additive Light Pools",
            "Soft radial glow pools under explosions, impacts, and reactor cores.",
            |pills| {
                for mode in ALL_LIGHT_POOL_MODES {
                    spawn_preset_pill(
                        pills,
                        mode.label(),
                        gfx.light_pools == mode,
                        UiAction::SetLightPoolMode(mode),
                    );
                }
            },
        );

        // Row 7: Articulated Parts & Banking
        spawn_on_off_row(
            list,
            "Articulated Parts & Banking",
            "Target-tracking turrets, counter-spinning rings, and ship turn banking.",
            gfx.articulated_parts,
            UiAction::SetArticulatedParts,
        );

        // Row 8: Combat VFX & Debris Density
        spawn_setting_row(
            list,
            "Combat VFX & Debris Density",
            "Scales active combat particle and hull-shatter debris budgets.",
            |pills| {
                for density in ALL_VFX_DENSITIES {
                    spawn_preset_pill(
                        pills,
                        density.label(),
                        gfx.vfx_density == density,
                        UiAction::SetVfxDensity(density),
                    );
                }
            },
        );

        // Row 9: Screen Shake
        spawn_on_off_row(
            list,
            "Screen Shake",
            "Camera recoil impulse on heavy weapon discharges and explosions.",
            settings.screen_shake,
            UiAction::SetScreenShake,
        );
    });

    spawn_settings_footer(root);
}
