//! Control mode pill, fleet stance strip, Defense Gate wave banner & turret build bar,
//! and open-sector Outpost build bar update systems.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::combat::is_destroyed;
use domain::defense::{turret_stats, wave_spawns_warden_boss};
use domain::fleet::FleetAssignment;
use domain::industry::{StructureKind, sector_supports_outposts, structure_stats};
use domain::sector::SectorId;
use domain::settings::DisplaySettings;
use domain::stronghold::sector_is_conquerable;
use sim::{
    ActiveSector, Alien, AsteroidNode, Boss, BossShieldPylon, DefensePhase, DefenseTurret,
    DefenseWaveState, FleetCommandState, FleetStance, FleetUnit, Health, MiningHub, OutpostFactory,
    Player, PlayerProgression, Position2D, SectorRegistry, WarpCore,
};

use crate::input::{ControlMode, FleetSelection};
use crate::settings::AppSettings;

use super::super::dev_bar::{DevSkipWave10Button, DevWarpStrongholdButton};

use super::super::theme::{
    CYAN_BORDER, EMERALD_BORDER, PANEL_BG, UiButtonStyle, active_glow_shadow, panel_shadow,
};
use super::super::tooltips::UiTooltip;
use super::super::{BlocksWorldInput, UiAction, UiState};
use super::spawn_panels::spawn_marked_hud_btn;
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
                            UiAction::SetFleetStance(stance),
                            UiButtonStyle::subtle(),
                            label,
                            10.5,
                            UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                            Color::srgb(0.92, 0.96, 1.0),
                            Display::Flex,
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
                        UiAction::AssignSelectedToSweep,
                        UiButtonStyle::primary(),
                        "[Q] CLEAR SECTOR",
                        10.5,
                        UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                        Color::srgb(0.45, 0.96, 1.0),
                        Display::None,
                    );
                });
        });
}

/// Syncs optional HUD panel visibility whenever `AppSettings` changes.
#[allow(clippy::type_complexity)]
pub(in super::super) fn sync_hud_visibility_system(
    settings: Res<AppSettings>,
    mut ui_state: ResMut<UiState>,
    mut nodes_q: ParamSet<(
        Query<&mut Node, With<HudShipBarsGroup>>,
        Query<&mut Node, With<FleetStanceStripRoot>>,
        Query<&mut Node, With<ControlModePillButton>>,
        Query<&mut Node, With<ControlsToggleButton>>,
        Query<&mut Node, With<ControlsPanel>>,
    )>,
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

/// Syncs the top-center clickable Control Mode pill whenever `ControlMode` changes.
#[allow(clippy::type_complexity)]
pub(in super::super) fn update_control_mode_pill_system(
    control_mode: Res<ControlMode>,
    mut btn_q: Query<
        (&mut UiButtonStyle, &mut BackgroundColor, &mut BorderColor),
        With<ControlModePillButton>,
    >,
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

/// Keeps the bottom-left Fleet Stance strip active highlight, `[Q] CLEAR SECTOR` tactical button,
/// top-left HUD Sweep Status Badge, and `SELECTED: N` badge in sync.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in super::super) fn update_fleet_stance_bar_system(
    active_sector: Res<ActiveSector>,
    control_mode: Res<ControlMode>,
    fleet_state: Res<FleetCommandState>,
    fleet_selection: Res<FleetSelection>,
    sector_registry: Res<SectorRegistry>,
    fleet_q: Query<(&FleetUnit, &Health)>,
    mut text_q: ParamSet<(
        Query<&mut Text, With<FleetSelectedBadgeText>>,
        Query<&mut Text, With<HudSweepBadgeText>>,
    )>,
    mut btn_q: Query<(&FleetStanceButton, &mut UiButtonStyle, &mut BoxShadow)>,
    mut sweep_nodes_q: ParamSet<(
        Query<&mut Node, With<FleetSweepButton>>,
        Query<&mut Node, With<HudSweepBadge>>,
    )>,
    mut last_keys: Local<(Option<(usize, usize, bool)>, Option<(u32, u32, bool)>)>,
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
    let selected = fleet_selection.selected_unit_ids.len();
    let sel_key = (total_units, selected, fleet_selection.attack_move_armed);
    if last_keys.0 != Some(sel_key)
        && let Ok(mut text) = text_q.p0().single_mut()
    {
        last_keys.0 = Some(sel_key);
        let next = if fleet_selection.attack_move_armed {
            format!("FLEET: {total_units}  |  SELECTED: {selected}  |  [A-MOVE]")
        } else {
            format!("FLEET: {total_units}  |  SELECTED: {selected}")
        };
        set_text_if_changed(&mut text, &next);
    }

    if let Ok(mut sweep_btn_node) = sweep_nodes_q.p0().single_mut() {
        let next = if *control_mode == ControlMode::TacticalCommand {
            Display::Flex
        } else {
            Display::None
        };
        if sweep_btn_node.display != next {
            sweep_btn_node.display = next;
        }
    }

    let active_order = sector_registry
        .sectors
        .get(&active_sector.current)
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
        let is_active = btn.0 == fleet_state.default_stance;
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

/// Shows/hides the Galaxy Gate Defense Wave Banner & Turret Build Bar and keeps their live text/highlights updated.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in super::super) fn update_defense_hud_system(
    active_sector: Res<ActiveSector>,
    defense_state: Res<DefenseWaveState>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    core_q: Query<&Health, With<WarpCore>>,
    aliens_q: Query<&Health, (With<Alien>, Without<WarpCore>)>,
    bosses_q: Query<&Health, (With<Boss>, Without<Alien>, Without<WarpCore>)>,
    pylons_q: Query<
        &Health,
        (
            With<BossShieldPylon>,
            Without<Boss>,
            Without<Alien>,
            Without<WarpCore>,
        ),
    >,
    mut banner_q: Query<
        &mut Node,
        (
            With<DefenseWaveBanner>,
            Without<DefenseBuildBar>,
            Without<StartWaveEarlyButton>,
            Without<DevSkipWave10Button>,
            Without<DevWarpStrongholdButton>,
        ),
    >,
    mut banner_text_q: Query<&mut Text, With<DefenseWaveBannerText>>,
    mut build_bar_q: Query<
        &mut Node,
        (
            With<DefenseBuildBar>,
            Without<DefenseWaveBanner>,
            Without<StartWaveEarlyButton>,
            Without<DevSkipWave10Button>,
            Without<DevWarpStrongholdButton>,
        ),
    >,
    mut start_btn_q: Query<
        &mut Node,
        (
            With<StartWaveEarlyButton>,
            Without<DefenseWaveBanner>,
            Without<DefenseBuildBar>,
            Without<DevSkipWave10Button>,
            Without<DevWarpStrongholdButton>,
        ),
    >,
    mut dev_skip_q: Query<
        &mut Node,
        (
            With<DevSkipWave10Button>,
            Without<DefenseWaveBanner>,
            Without<DefenseBuildBar>,
            Without<StartWaveEarlyButton>,
            Without<DevWarpStrongholdButton>,
        ),
    >,
    mut dev_warp_q: Query<
        &mut Node,
        (
            With<DevWarpStrongholdButton>,
            Without<DefenseWaveBanner>,
            Without<DefenseBuildBar>,
            Without<StartWaveEarlyButton>,
            Without<DevSkipWave10Button>,
        ),
    >,
    mut turret_btns_q: Query<(&DefenseTurretButton, &mut UiButtonStyle, &mut BoxShadow)>,
    mut last_banner_key: Local<Option<(u8, u32, u32, u32, usize, u32, bool)>>,
) {
    let in_defense = active_sector.current == SectorId::DefenseGate;
    let display = if in_defense {
        Display::Flex
    } else {
        Display::None
    };

    if let Ok(mut node) = banner_q.single_mut()
        && node.display != display
    {
        node.display = display;
    }
    if let Ok(mut node) = build_bar_q.single_mut()
        && node.display != display
    {
        node.display = display;
    }
    if let Ok(mut node) = dev_skip_q.single_mut()
        && node.display != display
    {
        node.display = display;
    }
    if let Ok(mut node) = dev_warp_q.single_mut() {
        let next = if sector_is_conquerable(active_sector.current) {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != next {
            node.display = next;
        }
    }

    if !in_defense {
        return;
    }

    let core_pct = core_q.single().ok().map_or(0u32, |hp| {
        if hp.max > 0.0 {
            ((hp.current / hp.max) * 100.0).clamp(0.0, 100.0).round() as u32
        } else {
            0
        }
    });
    let (phase_id, prep_secs, remaining) = match defense_state.phase {
        DefensePhase::Prep { remaining_secs } => (0u8, remaining_secs.ceil().max(0.0) as u32, 0),
        DefensePhase::Combat => (
            1u8,
            0,
            aliens_q.iter().filter(|h| !is_destroyed(h.current)).count()
                + bosses_q.iter().filter(|h| !is_destroyed(h.current)).count()
                + pylons_q.iter().filter(|h| !is_destroyed(h.current)).count()
                + defense_state.enemies_remaining_to_spawn.len(),
        ),
        DefensePhase::Victory => (2u8, 0, 0),
        DefensePhase::Inactive | DefensePhase::Defeated => (3u8, 0, 0),
    };
    let banner_key = (
        phase_id,
        prep_secs,
        defense_state.wave_number,
        core_pct,
        remaining,
        defense_state.highest_wave_cleared,
        defense_state.endless_mode,
    );
    if *last_banner_key != Some(banner_key)
        && let Ok(mut text) = banner_text_q.single_mut()
    {
        *last_banner_key = Some(banner_key);
        let w = defense_state.wave_number;
        let next = match phase_id {
            0 => {
                let nw = w.max(1);
                if nw == 10 && !defense_state.endless_mode {
                    format!(
                        "FINAL WAVE 10 PREP: {prep_secs}s — GALAXY GATE WARDEN INBOUND  •  CORE: {core_pct}%"
                    )
                } else if defense_state.endless_mode {
                    format!("ENDLESS PREP: {prep_secs}s  •  NEXT: WAVE {nw}  •  CORE: {core_pct}%")
                } else {
                    format!(
                        "PREP PHASE: {prep_secs}s — PLACE TURRETS  •  NEXT: WAVE {nw}  •  CORE: {core_pct}%"
                    )
                }
            }
            1 => {
                if wave_spawns_warden_boss(w) && !defense_state.endless_mode {
                    format!(
                        "FINAL WAVE {w} • BOSS: GALAXY GATE WARDEN • HOSTILES: {remaining} • CORE: {core_pct}%"
                    )
                } else if wave_spawns_warden_boss(w) {
                    format!(
                        "ENDLESS WAVE {w} • BOSS: GALAXY GATE WARDEN • HOSTILES: {remaining} • CORE: {core_pct}%"
                    )
                } else if defense_state.endless_mode {
                    format!(
                        "ENDLESS WAVE {w}  •  HOSTILES: {remaining}  •  CORE: {core_pct}%  •  BEST: W{}",
                        defense_state.highest_wave_cleared
                    )
                } else {
                    format!(
                        "WAVE {w}  •  HOSTILES: {remaining}  •  CORE: {core_pct}%  •  BEST: W{}",
                        defense_state.highest_wave_cleared
                    )
                }
            }
            2 => format!("GALAXY DEFENSE GATE CLEARED!  •  CORE: {core_pct}%"),
            _ => format!("GALAXY DEFENSE GATE  •  CORE: {core_pct}%"),
        };
        set_text_if_changed(&mut text, &next);
    }

    if let Ok(mut start_node) = start_btn_q.single_mut() {
        let next = if matches!(defense_state.phase, DefensePhase::Prep { .. }) {
            Display::Flex
        } else {
            Display::None
        };
        if start_node.display != next {
            start_node.display = next;
        }
    }

    for (btn, mut style, mut shadow) in &mut turret_btns_q {
        let stats = turret_stats(btn.0);
        let affordable =
            progression.credits >= stats.credit_cost && progression.scrap >= stats.scrap_cost;
        let armed = fleet_selection.pending_turret == Some(btn.0);
        let (next_style, next_shadow) = if armed {
            (UiButtonStyle::emerald(), active_glow_shadow(EMERALD_BORDER))
        } else if affordable {
            (UiButtonStyle::primary(), BoxShadow::default())
        } else {
            (UiButtonStyle::disabled(), BoxShadow::default())
        };
        if *style != next_style {
            *style = next_style;
        }
        if *shadow != next_shadow {
            *shadow = next_shadow;
        }
    }
}

const OUTPOST_BUILD_PROXIMITY_SQ: f32 = 600.0 * 600.0;

/// Shows/hides the open-sector `[OUTPOST BUILD]` toggle and Mining Hub / Turret Build Bar
/// using smart contextual visibility (Tactical Command, within 600px of an allied outpost,
/// open-sector turret, or asteroid resource node, or while the build bar / placement is active).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in super::super) fn update_outpost_hud_system(
    active_sector: Res<ActiveSector>,
    control_mode: Res<ControlMode>,
    mut ui_state: ResMut<UiState>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    player_q: Query<&Position2D, With<Player>>,
    hubs_q: Query<(&Position2D, &Health), (With<MiningHub>, Without<Player>)>,
    factories_q: Query<
        (&Position2D, &Health),
        (With<OutpostFactory>, Without<Player>, Without<MiningHub>),
    >,
    turrets_q: Query<
        (&DefenseTurret, &Position2D, &Health),
        (Without<Player>, Without<MiningHub>, Without<OutpostFactory>),
    >,
    asteroids_q: Query<
        &Position2D,
        (
            With<AsteroidNode>,
            Without<Player>,
            Without<MiningHub>,
            Without<OutpostFactory>,
            Without<DefenseTurret>,
        ),
    >,
    mut toggle_q: Query<&mut Node, (With<OutpostBuildToggleWrap>, Without<OutpostBuildBar>)>,
    mut bar_q: Query<&mut Node, (With<OutpostBuildBar>, Without<OutpostBuildToggleWrap>)>,
    mut btns_q: Query<(&OutpostStructureButton, &mut UiButtonStyle, &mut BoxShadow)>,
) {
    let supports_outposts = sector_supports_outposts(active_sector.current);
    if !supports_outposts {
        if ui_state.show_outpost_bar {
            ui_state.show_outpost_bar = false;
        }
        if let Ok(mut toggle_node) = toggle_q.single_mut()
            && toggle_node.display != Display::None
        {
            toggle_node.display = Display::None;
        }
        if let Ok(mut bar_node) = bar_q.single_mut()
            && bar_node.display != Display::None
        {
            bar_node.display = Display::None;
        }
        return;
    }

    let in_tactical = *control_mode == ControlMode::TacticalCommand;
    let has_pending = fleet_selection.pending_outpost_structure.is_some();

    let near_outpost_or_asteroid = if in_tactical || has_pending {
        true
    } else if let Ok(player_pos) = player_q.single() {
        let p = player_pos.0;
        hubs_q.iter().any(|(pos, hp)| {
            !is_destroyed(hp.current) && pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ
        }) || factories_q.iter().any(|(pos, hp)| {
            !is_destroyed(hp.current) && pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ
        }) || turrets_q.iter().any(|(turret, pos, hp)| {
            turret.structure_id > 0
                && !is_destroyed(hp.current)
                && pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ
        }) || asteroids_q
            .iter()
            .any(|pos| pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ)
    } else {
        false
    };

    // Flying away from outposts & asteroid nodes in Pilot mode with no placement armed auto-hides the bar.
    if !in_tactical && !has_pending && !near_outpost_or_asteroid && ui_state.show_outpost_bar {
        ui_state.show_outpost_bar = false;
    }

    let show_toggle =
        in_tactical || near_outpost_or_asteroid || ui_state.show_outpost_bar || has_pending;
    let show_bar = ui_state.show_outpost_bar || has_pending;

    if let Ok(mut toggle_node) = toggle_q.single_mut() {
        let next = if show_toggle {
            Display::Flex
        } else {
            Display::None
        };
        if toggle_node.display != next {
            toggle_node.display = next;
        }
    }

    if let Ok(mut bar_node) = bar_q.single_mut() {
        let next = if show_bar {
            Display::Flex
        } else {
            Display::None
        };
        if bar_node.display != next {
            bar_node.display = next;
        }
    }

    if !show_bar {
        return;
    }

    for (btn, mut style, mut shadow) in &mut btns_q {
        let stats = structure_stats(btn.0);
        let affordable = progression.credits >= stats.credit_cost
            && progression.scrap >= stats.scrap_cost
            && progression.ore >= stats.ore_cost;
        let armed = fleet_selection.pending_outpost_structure == Some(btn.0);
        let (next_style, next_shadow) = if armed {
            (UiButtonStyle::emerald(), active_glow_shadow(EMERALD_BORDER))
        } else if affordable {
            let base = match btn.0 {
                StructureKind::MiningHub => UiButtonStyle::amber(),
                StructureKind::Factory(_) => UiButtonStyle::emerald(),
                StructureKind::Turret(_) => UiButtonStyle::primary(),
            };
            (base, BoxShadow::default())
        } else {
            (UiButtonStyle::disabled(), BoxShadow::default())
        };
        if *style != next_style {
            *style = next_style;
        }
        if *shadow != next_shadow {
            *shadow = next_shadow;
        }
    }
}
