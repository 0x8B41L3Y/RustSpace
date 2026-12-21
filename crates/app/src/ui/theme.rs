//! Sci-fi UI color palette, button hover/press/flash animations, shadows, and cursor feedback.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};

pub(super) const PANEL_BG: Color = Color::srgba(0.04, 0.06, 0.11, 0.90);
pub(super) const CARD_BG: Color = Color::srgba(0.07, 0.10, 0.17, 0.95);
pub(super) const MODAL_BG: Color = Color::srgba(0.03, 0.05, 0.10, 0.97);
pub(super) const BACKDROP_BG: Color = Color::srgba(0.01, 0.02, 0.05, 0.72);
pub(super) const CYAN_BORDER: Color = Color::srgba(0.15, 0.85, 1.0, 0.78);
pub(super) const CYAN_BRIGHT: Color = Color::srgba(0.45, 0.96, 1.0, 1.0);
pub(super) const DIM_BORDER: Color = Color::srgba(0.25, 0.35, 0.50, 0.55);
pub(super) const AMBER_BORDER: Color = Color::srgba(1.0, 0.68, 0.22, 0.85);
pub(super) const EMERALD_BORDER: Color = Color::srgba(0.20, 0.95, 0.55, 0.85);

pub(super) const BTN_NORMAL: Color = Color::srgba(0.10, 0.16, 0.26, 0.95);
pub(super) const BTN_HOVER: Color = Color::srgba(0.15, 0.27, 0.42, 0.98);
pub(super) const BTN_PRESSED: Color = Color::srgba(0.20, 0.48, 0.65, 1.0);
pub(super) const BTN_ACTIVE: Color = Color::srgba(0.12, 0.40, 0.54, 0.96);
pub(super) const BTN_ACTIVE_HOVER: Color = Color::srgba(0.16, 0.52, 0.68, 1.0);
pub(super) const BTN_ACTIVE_PRESSED: Color = Color::srgba(0.24, 0.66, 0.82, 1.0);
pub(super) const BTN_DISABLED: Color = Color::srgba(0.11, 0.12, 0.16, 0.68);

pub(super) const FLASH_CYAN: Color = Color::srgba(0.45, 0.96, 1.0, 1.0);
pub(super) const FLASH_GREEN: Color = Color::srgba(0.25, 1.0, 0.60, 1.0);
pub(super) const FLASH_AMBER: Color = Color::srgba(1.0, 0.78, 0.25, 1.0);
pub(super) const FLASH_RED: Color = Color::srgba(1.0, 0.28, 0.30, 1.0);

/// Reusable styling & interactive state colors for Bevy 0.20.1 UI buttons.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub(super) struct UiButtonStyle {
    pub normal_bg: Color,
    pub hover_bg: Color,
    pub pressed_bg: Color,
    pub normal_border: Color,
    pub hover_border: Color,
    pub disabled: bool,
}

impl UiButtonStyle {
    #[must_use]
    pub(super) const fn primary() -> Self {
        Self {
            normal_bg: BTN_NORMAL,
            hover_bg: BTN_HOVER,
            pressed_bg: BTN_PRESSED,
            normal_border: CYAN_BORDER,
            hover_border: CYAN_BRIGHT,
            disabled: false,
        }
    }

    #[must_use]
    pub(super) const fn subtle() -> Self {
        Self {
            normal_bg: BTN_NORMAL,
            hover_bg: BTN_HOVER,
            pressed_bg: BTN_PRESSED,
            normal_border: DIM_BORDER,
            hover_border: CYAN_BORDER,
            disabled: false,
        }
    }

    #[must_use]
    pub(super) const fn active() -> Self {
        Self {
            normal_bg: BTN_ACTIVE,
            hover_bg: BTN_ACTIVE_HOVER,
            pressed_bg: BTN_ACTIVE_PRESSED,
            normal_border: CYAN_BORDER,
            hover_border: CYAN_BRIGHT,
            disabled: false,
        }
    }

    #[must_use]
    pub(super) const fn disabled() -> Self {
        Self {
            normal_bg: BTN_DISABLED,
            hover_bg: BTN_DISABLED,
            pressed_bg: BTN_DISABLED,
            normal_border: DIM_BORDER,
            hover_border: DIM_BORDER,
            disabled: true,
        }
    }

    #[must_use]
    pub(super) const fn amber() -> Self {
        Self {
            normal_bg: BTN_NORMAL,
            hover_bg: Color::srgba(0.26, 0.20, 0.11, 0.98),
            pressed_bg: Color::srgba(0.42, 0.30, 0.14, 1.0),
            normal_border: AMBER_BORDER,
            hover_border: Color::srgba(1.0, 0.85, 0.40, 1.0),
            disabled: false,
        }
    }

    #[must_use]
    pub(super) const fn emerald() -> Self {
        Self {
            normal_bg: BTN_NORMAL,
            hover_bg: Color::srgba(0.11, 0.32, 0.22, 0.98),
            pressed_bg: Color::srgba(0.16, 0.48, 0.32, 1.0),
            normal_border: EMERALD_BORDER,
            hover_border: Color::srgba(0.40, 1.0, 0.72, 1.0),
            disabled: false,
        }
    }

    #[must_use]
    pub(super) const fn danger() -> Self {
        Self {
            normal_bg: Color::srgba(0.24, 0.08, 0.10, 0.95),
            hover_bg: Color::srgba(0.38, 0.12, 0.14, 0.98),
            pressed_bg: Color::srgba(0.55, 0.16, 0.18, 1.0),
            normal_border: FLASH_RED,
            hover_border: Color::srgba(1.0, 0.48, 0.50, 1.0),
            disabled: false,
        }
    }

    #[must_use]
    pub(super) fn ammo_slot(accent: Color, selected: bool) -> Self {
        Self {
            normal_bg: if selected { BTN_ACTIVE } else { BTN_NORMAL },
            hover_bg: if selected {
                BTN_ACTIVE_HOVER
            } else {
                BTN_HOVER
            },
            pressed_bg: BTN_ACTIVE_PRESSED,
            normal_border: if selected {
                lerp_color(accent, Color::WHITE, 0.25)
            } else {
                accent.with_alpha(0.65)
            },
            hover_border: lerp_color(accent, Color::WHITE, 0.4),
            disabled: false,
        }
    }
}

/// Short highlight flash blended into a button or cooldown tile on click / ability ready.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct UiClickFlash {
    pub elapsed: f32,
    pub duration: f32,
    pub flash_color: Color,
}

impl UiClickFlash {
    #[must_use]
    pub(super) const fn new(flash_color: Color) -> Self {
        Self {
            elapsed: 0.0,
            duration: 0.18,
            flash_color,
        }
    }
}

/// Rest-state colors for non-button UI tiles (e.g., cooldown tiles) that can receive `UiClickFlash`.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct UiTileBaseColors {
    pub base_bg: Color,
    pub base_border: Color,
}

#[must_use]
pub(super) fn panel_shadow() -> BoxShadow {
    BoxShadow::new(
        Color::srgba(0.05, 0.45, 0.65, 0.24),
        Val::Px(0.0),
        Val::Px(2.0),
        Val::Px(1.0),
        Val::Px(10.0),
    )
}

#[must_use]
pub(super) fn modal_shadow() -> BoxShadow {
    BoxShadow::new(
        Color::srgba(0.08, 0.72, 0.95, 0.32),
        Val::Px(0.0),
        Val::Px(4.0),
        Val::Px(2.0),
        Val::Px(20.0),
    )
}

#[must_use]
pub(super) fn active_glow_shadow(color: Color) -> BoxShadow {
    BoxShadow::new(
        color.with_alpha(0.45),
        Val::Px(0.0),
        Val::Px(0.0),
        Val::Px(1.0),
        Val::Px(8.0),
    )
}

#[must_use]
pub(super) fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let a = a.to_srgba();
    let b = b.to_srgba();
    Color::srgba(
        a.red + (b.red - a.red) * t,
        a.green + (b.green - a.green) * t,
        a.blue + (b.blue - a.blue) * t,
        a.alpha + (b.alpha - a.alpha) * t,
    )
}

#[inline]
fn color_differs(a: Color, b: Color, eps: f32) -> bool {
    let a = a.to_srgba();
    let b = b.to_srgba();
    (a.red - b.red).abs() > eps
        || (a.green - b.green).abs() > eps
        || (a.blue - b.blue).abs() > eps
        || (a.alpha - b.alpha).abs() > eps
}

type UiButtonAnimRow = (
    Entity,
    &'static Hovered,
    Has<Pressed>,
    &'static UiButtonStyle,
    Option<&'static mut UiClickFlash>,
    &'static mut BackgroundColor,
    &'static mut BorderColor,
    Option<&'static mut UiTransform>,
);
type UiTileAnimRow = (
    Entity,
    &'static UiTileBaseColors,
    &'static mut UiClickFlash,
    &'static mut BackgroundColor,
    &'static mut BorderColor,
);

/// Smoothly interpolates button colors, borders, tactile scale, and click flashes every frame,
/// skipping writes for buttons already at rest within `1e-3`.
pub(super) fn animate_ui_buttons_system(
    mut commands: Commands,
    time: Res<Time>,
    mut buttons_q: Query<UiButtonAnimRow>,
    mut tiles_q: Query<UiTileAnimRow, Without<UiButtonStyle>>,
) {
    let dt = time.delta_secs();
    let smooth = 1.0 - (-18.0 * dt).exp();

    for (entity, hovered, pressed, style, flash_opt, mut bg, mut border, transform_opt) in
        &mut buttons_q
    {
        let (target_bg, target_border, target_scale) = if style.disabled {
            (style.normal_bg, style.normal_border, 1.0_f32)
        } else if pressed {
            (style.pressed_bg, style.hover_border, 0.95_f32)
        } else if hovered.get() {
            (style.hover_bg, style.hover_border, 1.03_f32)
        } else {
            (style.normal_bg, style.normal_border, 1.0_f32)
        };

        let mut flash_strength = 0.0_f32;
        let mut flash_color = Color::NONE;
        if let Some(mut flash) = flash_opt {
            flash.elapsed += dt;
            if flash.elapsed >= flash.duration {
                commands.entity(entity).remove::<UiClickFlash>();
            } else {
                flash_strength = (1.0 - flash.elapsed / flash.duration).clamp(0.0, 1.0);
                flash_color = flash.flash_color;
            }
        }

        let cur_bg = bg.as_ref().0;
        if flash_strength > 0.0 || color_differs(cur_bg, target_bg, 1e-3) {
            let mut next_bg = lerp_color(cur_bg, target_bg, smooth);
            if flash_strength > 0.0 {
                next_bg = lerp_color(next_bg, flash_color, flash_strength * 0.6);
            } else if !color_differs(next_bg, target_bg, 1e-3) {
                next_bg = target_bg;
            }
            if color_differs(cur_bg, next_bg, 1e-3)
                || (flash_strength == 0.0 && next_bg == target_bg)
            {
                bg.0 = next_bg;
            }
        }

        let cur_border = border.as_ref().top;
        if flash_strength > 0.0 || color_differs(cur_border, target_border, 1e-3) {
            let mut next_border = lerp_color(cur_border, target_border, smooth);
            if flash_strength > 0.0 {
                next_border = lerp_color(next_border, flash_color, flash_strength);
            } else if !color_differs(next_border, target_border, 1e-3) {
                next_border = target_border;
            }
            if color_differs(cur_border, next_border, 1e-3)
                || (flash_strength == 0.0 && next_border == target_border)
            {
                *border = BorderColor::all(next_border);
            }
        }

        if let Some(mut ui_transform) = transform_opt {
            let target_vec = Vec2::splat(target_scale);
            let cur_scale = ui_transform.as_ref().scale;
            if (cur_scale - target_vec).abs().max_element() > 1e-3 {
                let next_scale = cur_scale.lerp(target_vec, smooth);
                ui_transform.scale = if (next_scale - target_vec).abs().max_element() <= 1e-3 {
                    target_vec
                } else {
                    next_scale
                };
            }
        }
    }

    for (entity, base, mut flash, mut bg, mut border) in &mut tiles_q {
        flash.elapsed += dt;
        if flash.elapsed >= flash.duration {
            bg.0 = base.base_bg;
            *border = BorderColor::all(base.base_border);
            commands.entity(entity).remove::<UiClickFlash>();
        } else {
            let strength = (1.0 - flash.elapsed / flash.duration).clamp(0.0, 1.0);
            bg.0 = lerp_color(base.base_bg, flash.flash_color, strength * 0.55);
            *border = BorderColor::all(lerp_color(base.base_border, flash.flash_color, strength));
        }
    }
}

/// Switches the primary window cursor to `Pointer` while hovering any enabled `UiButton`.
pub(super) fn sync_ui_cursor_system(
    mut commands: Commands,
    buttons_q: Query<(&Hovered, &UiButtonStyle)>,
    mut window_q: Query<(Entity, Option<&mut CursorIcon>), With<PrimaryWindow>>,
) {
    let Ok((window_entity, cursor_opt)) = window_q.single_mut() else {
        return;
    };

    let hovering_enabled = buttons_q
        .iter()
        .any(|(hovered, style)| hovered.get() && !style.disabled);
    let desired = if hovering_enabled {
        SystemCursorIcon::Pointer
    } else {
        SystemCursorIcon::Default
    };

    if let Some(mut cursor) = cursor_opt {
        if cursor.as_system() != Some(&desired) {
            *cursor = CursorIcon::System(desired);
        }
    } else {
        commands
            .entity(window_entity)
            .insert(CursorIcon::System(desired));
    }
}
