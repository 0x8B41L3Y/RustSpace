//! Control mode pill, HUD visibility toggle sync, and fleet stance strip systems.

use bevy::ecs::system::SystemParam;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::combat::is_destroyed;
use domain::fleet::FleetAssignment;
use domain::settings::DisplaySettings;
use sim::{ActiveSector, FleetCommandState, FleetStance, FleetUnit, Health, SectorRegistry};

use crate::input::{ControlMode, FleetSelection};
use crate::settings::AppSettings;

use super::super::theme::{
    CYAN_BORDER, EMERALD_BORDER, PANEL_BG, UiButtonStyle, active_glow_shadow, panel_shadow,
};
use super::super::tooltips::UiTooltip;
use super::super::{BlocksWorldInput, UiAction, UiState};
use super::spawn_panels::{HudButtonSpec, spawn_marked_hud_btn};
use super::*;

pub(super) fn spawn_fleet_stance_strip(commands: &mut Commands, settings: &DisplaySettings) {
    commands
        .spawn((
            FleetStanceStripRoot,
            BlocksWorldInput,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                bottom: Val::Px(12.0),
                display: if settings.hud.show_fleet_strip {
                    Display::Flex
                } else {
                    Display::None
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::all(Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.2)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(CYAN_BORDER),
            panel_shadow(),
        ))
        .with_children(|strip| {
            strip.spawn((
                FleetSelectedBadgeText,
                Text::new("FLEET: 0  |  SELECTED: 0"),
                TextFont {
                    font_size: FontSize::Px(10.5),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));

            strip
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|row| {
                    for (stance, label, tip) in [
                        (
                            FleetStance::Escort,
                            "[Z] ESCORT",
                            "Follows your flagship in formation and engages nearby threats.",
                        ),
                        (
                            FleetStance::Engage,
                            "[X] ENGAGE",
                            "Aggressively pursues and attacks hostiles within sensor range.",
                        ),
                        (
                            FleetStance::Hold,
                            "[V] HOLD",
                            "Holds current position and fires on hostiles within weapon range.",
                        ),
                    ] {
                        spawn_marked_hud_btn(
                            row,
                            (FleetStanceButton(stance), UiTooltip::new(label, tip)),
                            HudButtonSpec {
                                action: UiAction::SetFleetStance(stance),
                                style: UiButtonStyle::subtle(),
                                label,
                                font_size: 10.5,
                                padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                                text_color: Color::srgb(0.92, 0.96, 1.0),
                                display: Display::Flex,
                            },
                        );
                    }
                    spawn_marked_hud_btn(
                        row,
                        (
                            FleetSweepButton,
                            UiTooltip::new(
                                "Sector Sweep [Q]",
                                "Dispatches selected fleet units to patrol and clear hostiles across the active sector.",
                            ),
                        ),
                        HudButtonSpec {
                            action: UiAction::AssignSelectedToSweep,
                            style: UiButtonStyle::primary(),
                            label: "[Q] CLEAR SECTOR",
                            font_size: 10.5,
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                            text_color: Color::srgb(0.45, 0.96, 1.0),
                            display: Display::None,
                        },
                    );
                });
        });
}

type HudVisibilityNodes<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Node, With<HudShipBarsGroup>>,
        Query<'static, 'static, &'static mut Node, With<FleetStanceStripRoot>>,
        Query<'static, 'static, &'static mut Node, With<ControlModePillButton>>,
        Query<'static, 'static, &'static mut Node, With<ControlsToggleButton>>,
        Query<'static, 'static, &'static mut Node, With<ControlsPanel>>,
    ),
>;

/// Syncs optional HUD panel visibility whenever `AppSettings` changes.
pub(in super::super) fn sync_hud_visibility_system(
    settings: Res<AppSettings>,
    mut ui_state: ResMut<UiState>,
    mut nodes_q: HudVisibilityNodes,
) {
    if !settings.is_changed() {
        return;
    }

    let hud = &settings.hud;
    let set_disp = |node: &mut Node, visible: bool| {
        let next = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != next {
            node.display = next;
        }
    };

    if let Ok(mut n) = nodes_q.p0().single_mut() {
        set_disp(&mut n, hud.show_ship_bars);
    }
    if let Ok(mut n) = nodes_q.p1().single_mut() {
        set_disp(&mut n, hud.show_fleet_strip);
    }
    if let Ok(mut n) = nodes_q.p2().single_mut() {
        set_disp(&mut n, hud.show_mode_pill);
    }
    if let Ok(mut n) = nodes_q.p3().single_mut() {
        set_disp(&mut n, hud.show_controls_button);
    }
    if !hud.show_controls_button {
        ui_state.show_controls = false;
        if let Ok(mut n) = nodes_q.p4().single_mut() {
            set_disp(&mut n, false);
        }
    }
}

type ControlModePillBtnQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut UiButtonStyle,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
    ),
    With<ControlModePillButton>,
>;

/// Syncs the top-center clickable Control Mode pill whenever `ControlMode` changes.
pub(in super::super) fn update_control_mode_pill_system(
    control_mode: Res<ControlMode>,
    mut btn_q: ControlModePillBtnQuery,
    mut text_q: Query<(&mut Text, &mut TextColor), With<ControlModePillText>>,
) {
    if !control_mode.is_changed() {
        return;
    }

    let (label, text_color, style, border_color) = match *control_mode {
        ControlMode::Pilot => (
            "[PILOT • TAB]",
            Color::srgb(0.45, 0.96, 1.0),
            UiButtonStyle::primary(),
            CYAN_BORDER,
        ),
        ControlMode::TacticalCommand => (
            "[TACTICAL COMMAND • TAB]",
            Color::srgb(1.0, 0.88, 0.35),
            UiButtonStyle::amber(),
            Color::srgba(1.0, 0.78, 0.22, 0.95),
        ),
    };

    if let Ok((mut btn_style, mut bg, mut border)) = btn_q.single_mut() {
        *btn_style = style;
        bg.0 = style.normal_bg;
        *border = BorderColor::all(border_color);
    }

    if let Ok((mut text, mut color)) = text_q.single_mut() {
        set_text_if_changed(&mut text, label);
        color.0 = text_color;
    }
}

#[derive(SystemParam)]
pub(in super::super) struct FleetStanceBarRes<'w> {
    active_sector: Res<'w, ActiveSector>,
    control_mode: Res<'w, ControlMode>,
    fleet_state: Res<'w, FleetCommandState>,
    fleet_selection: Res<'w, FleetSelection>,
    sector_registry: Res<'w, SectorRegistry>,
}

type FleetStanceTexts<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<FleetSelectedBadgeText>>,
        Query<'static, 'static, &'static mut Text, With<HudSweepBadgeText>>,
    ),
>;

type FleetStanceSweepNodes<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Node, With<FleetSweepButton>>,
        Query<'static, 'static, &'static mut Node, With<HudSweepBadge>>,
    ),
>;

type FleetStanceLastKeys = (Option<(usize, usize, bool)>, Option<(u32, u32, bool)>);

/// Keeps the bottom-left Fleet Stance strip active highlight, `[Q] CLEAR SECTOR` tactical button,
/// top-left HUD Sweep Status Badge, and `SELECTED: N` badge in sync.
pub(in super::super) fn update_fleet_stance_bar_system(
    res: FleetStanceBarRes,
    fleet_q: Query<(&FleetUnit, &Health)>,
    mut text_q: FleetStanceTexts,
    mut btn_q: Query<(&FleetStanceButton, &mut UiButtonStyle, &mut BoxShadow)>,
    mut sweep_nodes_q: FleetStanceSweepNodes,
    mut last_keys: Local<FleetStanceLastKeys>,
) {
    let mut total_units = 0usize;
    let mut live_sweepers = 0u32;
    for (u, hp) in &fleet_q {
        if !is_destroyed(hp.current) {
            total_units += 1;
            if matches!(u.assignment, FleetAssignment::SectorSweep { .. }) {
                live_sweepers += 1;
            }
        }
    }
    let selected = res.fleet_selection.selected_unit_ids.len();
    let sel_key = (total_units, selected, res.fleet_selection.attack_move_armed);
    if last_keys.0 != Some(sel_key)
        && let Ok(mut text) = text_q.p0().single_mut()
    {
        last_keys.0 = Some(sel_key);
        let next = if res.fleet_selection.attack_move_armed {
            format!("FLEET: {total_units}  |  SELECTED: {selected}  |  [A-MOVE]")
        } else {
            format!("FLEET: {total_units}  |  SELECTED: {selected}")
        };
        set_text_if_changed(&mut text, &next);
    }

    if let Ok(mut sweep_btn_node) = sweep_nodes_q.p0().single_mut() {
        let next = if *res.control_mode == ControlMode::TacticalCommand {
            Display::Flex
        } else {
            Display::None
        };
        if sweep_btn_node.display != next {
            sweep_btn_node.display = next;
        }
    }

    let active_order = res
        .sector_registry
        .sectors
        .get(&res.active_sector.current)
        .map(|d| d.sweep_order)
        .filter(|o| o.enabled);
    if let Ok(mut badge_node) = sweep_nodes_q.p1().single_mut() {
        let next = if active_order.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if badge_node.display != next {
            badge_node.display = next;
        }
    }
    if let Some(order) = active_order {
        let sweep_key = (live_sweepers, order.target_total(), order.auto_reinforce);
        if last_keys.1 != Some(sweep_key)
            && let Ok(mut badge_text) = text_q.p1().single_mut()
        {
            last_keys.1 = Some(sweep_key);
            let next = format!(
                "SWEEP: {}/{} • AUTO-REINFORCE {}",
                live_sweepers,
                order.target_total(),
                if order.auto_reinforce { "ON" } else { "OFF" }
            );
            set_text_if_changed(&mut badge_text, &next);
        }
    }

    for (btn, mut style, mut shadow) in &mut btn_q {
        let is_active = btn.0 == res.fleet_state.default_stance;
        let (next_style, next_shadow) = if is_active {
            let active_style = match btn.0 {
                FleetStance::Escort => UiButtonStyle::active(),
                FleetStance::Engage => UiButtonStyle::amber(),
                FleetStance::Hold => UiButtonStyle::emerald(),
            };
            let glow = match btn.0 {
                FleetStance::Escort => CYAN_BORDER,
                FleetStance::Engage => Color::srgba(1.0, 0.72, 0.20, 0.85),
                FleetStance::Hold => EMERALD_BORDER,
            };
            (active_style, active_glow_shadow(glow))
        } else {
            (UiButtonStyle::subtle(), BoxShadow::default())
        };
        if *style != next_style {
            *style = next_style;
        }
        if *shadow != next_shadow {
            *shadow = next_shadow;
        }
    }
}
