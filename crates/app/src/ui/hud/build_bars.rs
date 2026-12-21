//! Defense Gate wave banner & turret build bar and open-sector Outpost build bar update systems.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::defense::{turret_stats, wave_spawns_warden_boss};
use domain::industry::{StructureKind, sector_supports_outposts, structure_stats};
use domain::sector::SectorId;
use domain::stronghold::sector_is_conquerable;
use sim::{
    ActiveSector, Alien, AsteroidNode, Boss, BossShieldPylon, DefensePhase, DefenseTurret,
    DefenseWaveState, Health, MiningHub, OutpostFactory, Player, PlayerProgression, Position2D,
    WarpCore,
};

use crate::input::{ControlMode, FleetSelection};

use super::super::UiState;
use super::super::dev_bar::{DevSkipWave10Button, DevWarpStrongholdButton};
use super::super::theme::{EMERALD_BORDER, UiButtonStyle, active_glow_shadow};
use super::*;

#[derive(SystemParam)]
pub(in super::super) struct DefenseHudRes<'w> {
    active_sector: Res<'w, ActiveSector>,
    defense_state: Res<'w, DefenseWaveState>,
    progression: Res<'w, PlayerProgression>,
    fleet_selection: Res<'w, FleetSelection>,
}

type DefenseBossesQuery<'w, 's> =
    Query<'w, 's, &'static Health, (With<Boss>, Without<Alien>, Without<WarpCore>)>;

type DefensePylonsQuery<'w, 's> = Query<
    'w,
    's,
    &'static Health,
    (
        With<BossShieldPylon>,
        Without<Boss>,
        Without<Alien>,
        Without<WarpCore>,
    ),
>;

#[derive(SystemParam)]
pub(in super::super) struct DefenseHudTargets<'w, 's> {
    core_q: Query<'w, 's, &'static Health, With<WarpCore>>,
    aliens_q: Query<'w, 's, &'static Health, (With<Alien>, Without<WarpCore>)>,
    bosses_q: DefenseBossesQuery<'w, 's>,
    pylons_q: DefensePylonsQuery<'w, 's>,
}

type DefenseBannerNodes<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Node, With<DefenseWaveBanner>>,
        Query<'static, 'static, &'static mut Node, With<DefenseBuildBar>>,
        Query<'static, 'static, &'static mut Node, With<StartWaveEarlyButton>>,
        Query<'static, 'static, &'static mut Node, With<DevSkipWave10Button>>,
        Query<'static, 'static, &'static mut Node, With<DevWarpStrongholdButton>>,
    ),
>;

type DefenseBannerKey = (u8, u32, u32, u32, usize, u32, bool);

/// Shows/hides the Galaxy Gate Defense Wave Banner & Turret Build Bar and keeps their live text/highlights updated.
pub(in super::super) fn update_defense_hud_system(
    res: DefenseHudRes,
    targets: DefenseHudTargets,
    mut nodes_q: DefenseBannerNodes,
    mut banner_text_q: Query<&mut Text, With<DefenseWaveBannerText>>,
    mut turret_btns_q: Query<(&DefenseTurretButton, &mut UiButtonStyle, &mut BoxShadow)>,
    mut last_banner_key: Local<Option<DefenseBannerKey>>,
) {
    let in_defense = res.active_sector.current == SectorId::DefenseGate;
    let display = if in_defense {
        Display::Flex
    } else {
        Display::None
    };

    if let Ok(mut node) = nodes_q.p0().single_mut()
        && node.display != display
    {
        node.display = display;
    }
    if let Ok(mut node) = nodes_q.p1().single_mut()
        && node.display != display
    {
        node.display = display;
    }
    if let Ok(mut node) = nodes_q.p3().single_mut()
        && node.display != display
    {
        node.display = display;
    }
    if let Ok(mut node) = nodes_q.p4().single_mut() {
        let next = if sector_is_conquerable(res.active_sector.current) {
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

    let core_pct = targets.core_q.single().ok().map_or(0u32, |hp| {
        if hp.max > 0.0 {
            ((hp.current / hp.max) * 100.0).clamp(0.0, 100.0).round() as u32
        } else {
            0
        }
    });
    let (phase_id, prep_secs, remaining) = match res.defense_state.phase {
        DefensePhase::Prep { remaining_secs } => (0u8, remaining_secs.ceil().max(0.0) as u32, 0),
        DefensePhase::Combat => (
            1u8,
            0,
            targets
                .aliens_q
                .iter()
                .filter(|h| !is_destroyed(h.current))
                .count()
                + targets
                    .bosses_q
                    .iter()
                    .filter(|h| !is_destroyed(h.current))
                    .count()
                + targets
                    .pylons_q
                    .iter()
                    .filter(|h| !is_destroyed(h.current))
                    .count()
                + res.defense_state.enemies_remaining_to_spawn.len(),
        ),
        DefensePhase::Victory => (2u8, 0, 0),
        DefensePhase::Inactive | DefensePhase::Defeated => (3u8, 0, 0),
    };
    let banner_key = (
        phase_id,
        prep_secs,
        res.defense_state.wave_number,
        core_pct,
        remaining,
        res.defense_state.highest_wave_cleared,
        res.defense_state.endless_mode,
    );
    if *last_banner_key != Some(banner_key)
        && let Ok(mut text) = banner_text_q.single_mut()
    {
        *last_banner_key = Some(banner_key);
        let w = res.defense_state.wave_number;
        let next = match phase_id {
            0 => {
                let nw = w.max(1);
                if nw == 10 && !res.defense_state.endless_mode {
                    format!(
                        "FINAL WAVE 10 PREP: {prep_secs}s — GALAXY GATE WARDEN INBOUND  •  CORE: {core_pct}%"
                    )
                } else if res.defense_state.endless_mode {
                    format!("ENDLESS PREP: {prep_secs}s  •  NEXT: WAVE {nw}  •  CORE: {core_pct}%")
                } else {
                    format!(
                        "PREP PHASE: {prep_secs}s — PLACE TURRETS  •  NEXT: WAVE {nw}  •  CORE: {core_pct}%"
                    )
                }
            }
            1 => {
                if wave_spawns_warden_boss(w) && !res.defense_state.endless_mode {
                    format!(
                        "FINAL WAVE {w} • BOSS: GALAXY GATE WARDEN • HOSTILES: {remaining} • CORE: {core_pct}%"
                    )
                } else if wave_spawns_warden_boss(w) {
                    format!(
                        "ENDLESS WAVE {w} • BOSS: GALAXY GATE WARDEN • HOSTILES: {remaining} • CORE: {core_pct}%"
                    )
                } else if res.defense_state.endless_mode {
                    format!(
                        "ENDLESS WAVE {w}  •  HOSTILES: {remaining}  •  CORE: {core_pct}%  •  BEST: W{}",
                        res.defense_state.highest_wave_cleared
                    )
                } else {
                    format!(
                        "WAVE {w}  •  HOSTILES: {remaining}  •  CORE: {core_pct}%  •  BEST: W{}",
                        res.defense_state.highest_wave_cleared
                    )
                }
            }
            2 => format!("GALAXY DEFENSE GATE CLEARED!  •  CORE: {core_pct}%"),
            _ => format!("GALAXY DEFENSE GATE  •  CORE: {core_pct}%"),
        };
        set_text_if_changed(&mut text, &next);
    }

    if let Ok(mut start_node) = nodes_q.p2().single_mut() {
        let next = if matches!(res.defense_state.phase, DefensePhase::Prep { .. }) {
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
        let affordable = res.progression.credits >= stats.credit_cost
            && res.progression.scrap >= stats.scrap_cost;
        let armed = res.fleet_selection.pending_turret == Some(btn.0);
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

#[derive(SystemParam)]
pub(in super::super) struct OutpostHudRes<'w> {
    active_sector: Res<'w, ActiveSector>,
    control_mode: Res<'w, ControlMode>,
    ui_state: ResMut<'w, UiState>,
    progression: Res<'w, PlayerProgression>,
    fleet_selection: Res<'w, FleetSelection>,
}

type OutpostFactoriesQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Position2D, &'static Health),
    (With<OutpostFactory>, Without<Player>, Without<MiningHub>),
>;
type OutpostTurretsQuery<'w, 's> = Query<
    'w,
    's,
    (&'static DefenseTurret, &'static Position2D, &'static Health),
    (Without<Player>, Without<MiningHub>, Without<OutpostFactory>),
>;
type OutpostAsteroidsQuery<'w, 's> = Query<
    'w,
    's,
    &'static Position2D,
    (
        With<AsteroidNode>,
        Without<Player>,
        Without<MiningHub>,
        Without<OutpostFactory>,
        Without<DefenseTurret>,
    ),
>;

type OutpostHubsQuery<'w, 's> =
    Query<'w, 's, (&'static Position2D, &'static Health), (With<MiningHub>, Without<Player>)>;

#[derive(SystemParam)]
pub(in super::super) struct OutpostProximityQueries<'w, 's> {
    player_q: Query<'w, 's, &'static Position2D, With<Player>>,
    hubs_q: OutpostHubsQuery<'w, 's>,
    factories_q: OutpostFactoriesQuery<'w, 's>,
    turrets_q: OutpostTurretsQuery<'w, 's>,
    asteroids_q: OutpostAsteroidsQuery<'w, 's>,
}

type OutpostBarNodes<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Node, With<OutpostBuildToggleWrap>>,
        Query<'static, 'static, &'static mut Node, With<OutpostBuildBar>>,
    ),
>;

/// Shows/hides the open-sector `[OUTPOST BUILD]` toggle and Mining Hub / Turret Build Bar
/// using smart contextual visibility (Tactical Command, within 600px of an allied outpost,
/// open-sector turret, or asteroid resource node, or while the build bar / placement is active).
pub(in super::super) fn update_outpost_hud_system(
    mut res: OutpostHudRes,
    prox: OutpostProximityQueries,
    mut nodes_q: OutpostBarNodes,
    mut btns_q: Query<(&OutpostStructureButton, &mut UiButtonStyle, &mut BoxShadow)>,
) {
    let supports_outposts = sector_supports_outposts(res.active_sector.current);
    if !supports_outposts {
        if res.ui_state.show_outpost_bar {
            res.ui_state.show_outpost_bar = false;
        }
        if let Ok(mut toggle_node) = nodes_q.p0().single_mut()
            && toggle_node.display != Display::None
        {
            toggle_node.display = Display::None;
        }
        if let Ok(mut bar_node) = nodes_q.p1().single_mut()
            && bar_node.display != Display::None
        {
            bar_node.display = Display::None;
        }
        return;
    }

    let in_tactical = *res.control_mode == ControlMode::TacticalCommand;
    let has_pending = res.fleet_selection.pending_outpost_structure.is_some();

    let near_outpost_or_asteroid = if in_tactical || has_pending {
        true
    } else if let Ok(player_pos) = prox.player_q.single() {
        let p = player_pos.0;
        prox.hubs_q.iter().any(|(pos, hp)| {
            !is_destroyed(hp.current) && pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ
        }) || prox.factories_q.iter().any(|(pos, hp)| {
            !is_destroyed(hp.current) && pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ
        }) || prox.turrets_q.iter().any(|(turret, pos, hp)| {
            turret.structure_id > 0
                && !is_destroyed(hp.current)
                && pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ
        }) || prox
            .asteroids_q
            .iter()
            .any(|pos| pos.0.distance_squared(p) <= OUTPOST_BUILD_PROXIMITY_SQ)
    } else {
        false
    };

    // Flying away from outposts & asteroid nodes in Pilot mode with no placement armed auto-hides the bar.
    if !in_tactical && !has_pending && !near_outpost_or_asteroid && res.ui_state.show_outpost_bar {
        res.ui_state.show_outpost_bar = false;
    }

    let show_toggle =
        in_tactical || near_outpost_or_asteroid || res.ui_state.show_outpost_bar || has_pending;
    let show_bar = res.ui_state.show_outpost_bar || has_pending;

    if let Ok(mut toggle_node) = nodes_q.p0().single_mut() {
        let next = if show_toggle {
            Display::Flex
        } else {
            Display::None
        };
        if toggle_node.display != next {
            toggle_node.display = next;
        }
    }

    if let Ok(mut bar_node) = nodes_q.p1().single_mut() {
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
        let affordable = res.progression.credits >= stats.credit_cost
            && res.progression.scrap >= stats.scrap_cost
            && res.progression.ore >= stats.ore_cost;
        let armed = res.fleet_selection.pending_outpost_structure == Some(btn.0);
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
