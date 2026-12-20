//! Tactical Mining Hub Inspector and Outpost Factory Inspector + Base Raid Warning Banner systems.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::economy::format_credits_short;
use domain::fleet::{FleetAssignment, FleetUnitKind};
use domain::industry::{
    FactoryKind, ForgeRecipe, MAX_MINING_HUB_TIER, MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST,
    ShipyardOutputMode, ShipyardRecipe, calculate_structure_repair_cost, factory_stats,
    hub_bot_cap, mining_hub_upgrade_cost,
};
use sim::{
    EmpireOverviewCache, EmpireReserveState, FleetUnit, Health, MiningBot, MiningHub,
    OutpostFactory, OutpostRaidStartedMessage, PlayerProgression, Shield, SimPaused,
};

use crate::input::{ControlMode, FleetSelection};
use crate::settings::AppSettings;

use super::super::theme::UiButtonStyle;
use super::*;

#[derive(SystemParam)]
pub(in super::super) struct FactoryInspectorRes<'w> {
    time: Res<'w, Time>,
    paused: Res<'w, SimPaused>,
    control_mode: Res<'w, ControlMode>,
    settings: Res<'w, AppSettings>,
    progression: Res<'w, PlayerProgression>,
    fleet_selection: Res<'w, FleetSelection>,
    empire_cache: Res<'w, EmpireOverviewCache>,
    reserve_state: Res<'w, EmpireReserveState>,
    anim: ResMut<'w, HudAnimationState>,
}

#[derive(PartialEq, Eq)]
struct FactoryStatsKey {
    kind: FactoryKind,
    pct_int: u32,
    forge_recipe: ForgeRecipe,
    shipyard_recipe: ShipyardRecipe,
    hp_cur: u32,
    hp_max: u32,
    sh_cur: u32,
    sh_max: u32,
}

#[derive(Default)]
pub(in super::super) struct FactoryInspectorCache {
    stats_key: Option<FactoryStatsKey>,
    output_mode: Option<ShipyardOutputMode>,
    repair_key: Option<(u32, u32)>,
}

#[derive(Default)]
pub(in super::super) struct HubInspectorCache {
    title_tier: Option<u8>,
    stats_key: Option<(usize, usize, u32, u32, u32, u32)>,
    garrison_key: Option<(u32, u32, u32)>,
    upgrade_tier: Option<u8>,
    repair_key: Option<(u32, u32)>,
}

/// Keeps the Tactical Factory Inspector card and pulsing Base Raid Warning Banner synced.
#[allow(clippy::type_complexity)]
pub(in super::super) fn update_factory_inspector_and_raid_banner_system(
    mut res: FactoryInspectorRes,
    mut raid_msgs: MessageReader<OutpostRaidStartedMessage>,
    factories_q: Query<(&OutpostFactory, &Health, &Shield)>,
    mut cache: Local<FactoryInspectorCache>,
    mut nodes_q: ParamSet<(
        Query<&mut Node, With<FactoryInspectorCard>>,
        Query<&mut Node, With<FactoryForgeRecipeRow>>,
        Query<&mut Node, With<FactoryShipyardRecipeRow>>,
        Query<&mut Node, With<FactoryShipyardControlsRow>>,
        Query<&mut Node, With<FactoryInspectorStatusPill>>,
        Query<&mut Node, With<RaidAlertBanner>>,
        Query<&mut Node, With<FactoryInspectorRepairButton>>,
    )>,
    mut text_q: ParamSet<(
        Query<&mut Text, With<FactoryInspectorTitleText>>,
        Query<&mut Text, With<FactoryInspectorStatsText>>,
        Query<&mut Text, With<FactoryInspectorStatusPillText>>,
        Query<&mut Text, With<FactoryPauseButtonText>>,
        Query<&mut Text, With<FactoryOutputModeButtonText>>,
        Query<&mut Text, With<FactoryInspectorRepairText>>,
    )>,
    mut btns_q: ParamSet<(
        Query<(&FactoryForgeRecipeBtn, &mut UiButtonStyle)>,
        Query<(&FactoryShipyardRecipeBtn, &mut UiButtonStyle)>,
        Query<&mut UiButtonStyle, With<FactoryPauseButton>>,
        Query<&mut UiButtonStyle, With<FactoryOutputModeButton>>,
        Query<&mut UiButtonStyle, With<FactoryInspectorRepairButton>>,
    )>,
) {
    if raid_msgs.read().count() > 0 {
        res.anim.raid_banner_timer = 6.0;
    }
    if !res.paused.0 && res.anim.raid_banner_timer > 0.0 {
        res.anim.raid_banner_timer = (res.anim.raid_banner_timer - res.time.delta_secs()).max(0.0);
    }
    if let Ok(mut bnode) = nodes_q.p5().single_mut() {
        let next = if res.anim.raid_banner_timer > 0.0 {
            Display::Flex
        } else {
            Display::None
        };
        if bnode.display != next {
            bnode.display = next;
        }
    }

    let selected_factory = if *res.control_mode == ControlMode::TacticalCommand {
        res.fleet_selection.selected_factory_id.and_then(|id| {
            factories_q
                .iter()
                .find(|(f, hp, _)| f.structure_id == id && !is_destroyed(hp.current))
        })
    } else {
        None
    };

    let Some((factory, hp, sh)) = selected_factory else {
        if let Ok(mut card_node) = nodes_q.p0().single_mut()
            && card_node.display != Display::None
        {
            card_node.display = Display::None;
        }
        return;
    };

    if let Ok(mut card_node) = nodes_q.p0().single_mut() {
        if card_node.display != Display::Flex {
            card_node.display = Display::Flex;
        }
        let target_bottom = Val::Px(res.settings.hud.minimap_size.inspector_bottom_offset());
        if card_node.bottom != target_bottom {
            card_node.bottom = target_bottom;
        }
    }
    let fstats = factory_stats(factory.kind);

    if let Ok(mut title) = text_q.p0().single_mut() {
        set_text_if_changed(&mut title, fstats.display_name);
    }
    let pct_int = (factory.cycle_progress * 100.0).clamp(0.0, 100.0).round() as u32;
    let stats_key = FactoryStatsKey {
        kind: factory.kind,
        pct_int,
        forge_recipe: factory.forge_recipe,
        shipyard_recipe: factory.shipyard_recipe,
        hp_cur: hp.current.round().max(0.0) as u32,
        hp_max: hp.max.round().max(0.0) as u32,
        sh_cur: sh.current.round().max(0.0) as u32,
        sh_max: sh.max.round().max(0.0) as u32,
    };
    if cache.stats_key.as_ref() != Some(&stats_key)
        && let Ok(mut stats) = text_q.p1().single_mut()
    {
        let recipe_str = match factory.kind {
            FactoryKind::ScrapSmelter => "25 Ore → +1.8K C / +12 Scrap".to_string(),
            FactoryKind::MunitionsForge => {
                format!("Recipe: {}", factory.forge_recipe.short_label())
            }
            FactoryKind::FleetShipyard => {
                format!("Recipe: {}", factory.shipyard_recipe.short_label())
            }
        };
        let next = format!(
            "Progress: {pct_int}%  •  {recipe_str}\nHP: {}/{}  •  SHD: {}/{}",
            stats_key.hp_cur, stats_key.hp_max, stats_key.sh_cur, stats_key.sh_max
        );
        cache.stats_key = Some(stats_key);
        set_text_if_changed(&mut stats, &next);
    }

    let eco = &res.empire_cache.economy;
    let supply_cap = eco.global_supply_cap;
    let total_supply = eco
        .total_fleet_ships
        .saturating_add(res.reserve_state.pool.total());
    let status_pill_label: Option<&'static str> = if factory.paused {
        Some("PAUSED")
    } else if factory.kind == FactoryKind::FleetShipyard
        && res.reserve_state.shipyards_globally_paused
    {
        Some("ALL SHIPYARDS PAUSED")
    } else if factory.kind == FactoryKind::FleetShipyard && total_supply >= supply_cap {
        Some("GLOBAL SUPPLY CAP REACHED")
    } else {
        None
    };

    if let Ok(mut pill_node) = nodes_q.p4().single_mut() {
        let next = if status_pill_label.is_some() {
            Display::Flex
        } else {
            Display::None
        };
        if pill_node.display != next {
            pill_node.display = next;
        }
    }
    if let Some(label) = status_pill_label
        && let Ok(mut ptext) = text_q.p2().single_mut()
    {
        set_text_if_changed(&mut ptext, label);
    }

    if let Ok(mut frow) = nodes_q.p1().single_mut() {
        let next = if factory.kind == FactoryKind::MunitionsForge {
            Display::Flex
        } else {
            Display::None
        };
        if frow.display != next {
            frow.display = next;
        }
    }
    if let Ok(mut srow) = nodes_q.p2().single_mut() {
        let next = if factory.kind == FactoryKind::FleetShipyard {
            Display::Flex
        } else {
            Display::None
        };
        if srow.display != next {
            srow.display = next;
        }
    }
    if let Ok(mut crow) = nodes_q.p3().single_mut() {
        let next = if factory.kind == FactoryKind::FleetShipyard {
            Display::Flex
        } else {
            Display::None
        };
        if crow.display != next {
            crow.display = next;
        }
    }

    if factory.kind == FactoryKind::FleetShipyard {
        let pause_label = if factory.paused {
            "[RESUME]"
        } else {
            "[PAUSE]"
        };
        if let Ok(mut t) = text_q.p3().single_mut() {
            set_text_if_changed(&mut t, pause_label);
        }
        if cache.output_mode != Some(factory.output_mode)
            && let Ok(mut t) = text_q.p4().single_mut()
        {
            cache.output_mode = Some(factory.output_mode);
            let out_label = format!("[OUTPUT: {}]", factory.output_mode.short_label());
            set_text_if_changed(&mut t, &out_label);
        }
        if let Ok(mut style) = btns_q.p2().single_mut() {
            let next = if factory.paused {
                UiButtonStyle::amber()
            } else {
                UiButtonStyle::subtle()
            };
            if *style != next {
                *style = next;
            }
        }
        if let Ok(mut style) = btns_q.p3().single_mut() {
            let next = UiButtonStyle::primary();
            if *style != next {
                *style = next;
            }
        }
    }

    for (btn, mut style) in &mut btns_q.p0() {
        let next = if btn.0 == factory.forge_recipe {
            UiButtonStyle::active()
        } else {
            UiButtonStyle::subtle()
        };
        if *style != next {
            *style = next;
        }
    }
    for (btn, mut style) in &mut btns_q.p1() {
        let next = if btn.0 == factory.shipyard_recipe {
            UiButtonStyle::emerald()
        } else {
            UiButtonStyle::subtle()
        };
        if *style != next {
            *style = next;
        }
    }

    let damaged = hp.current < hp.max - 1.0;
    if let Ok(mut rnode) = nodes_q.p6().single_mut() {
        let next = if damaged {
            Display::Flex
        } else {
            Display::None
        };
        if rnode.display != next {
            rnode.display = next;
        }
    }
    if damaged {
        let (r_credits, r_scrap) = calculate_structure_repair_cost(
            hp.current,
            hp.max,
            fstats.credit_cost,
            fstats.scrap_cost,
        );
        let affordable = res.progression.credits >= r_credits && res.progression.scrap >= r_scrap;
        let repair_key = (r_credits, r_scrap);
        if cache.repair_key != Some(repair_key)
            && let Ok(mut rtext) = text_q.p5().single_mut()
        {
            cache.repair_key = Some(repair_key);
            let label = format!(
                "REPAIR ({} C + {} Scrap)",
                format_credits_short(r_credits),
                r_scrap
            );
            set_text_if_changed(&mut rtext, &label);
        }
        if let Ok(mut rstyle) = btns_q.p4().single_mut() {
            let next = if affordable {
                UiButtonStyle::emerald()
            } else {
                UiButtonStyle::disabled()
            };
            if *rstyle != next {
                *rstyle = next;
            }
        }
    }
}

/// Keeps the Tactical Mining Hub Inspector card synced to the currently selected [`MiningHub`].
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in super::super) fn update_hub_inspector_system(
    control_mode: Res<ControlMode>,
    settings: Res<AppSettings>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    mut cache: Local<HubInspectorCache>,
    hubs_q: Query<(&MiningHub, &Health, &Shield)>,
    bots_q: Query<(&MiningBot, &Health), Without<MiningHub>>,
    fleet_q: Query<(&FleetUnit, &Health), (Without<MiningHub>, Without<MiningBot>)>,
    mut card_q: Query<
        &mut Node,
        (
            With<HubInspectorCard>,
            Without<HubInspectorAssignButton>,
            Without<HubInspectorRepairButton>,
        ),
    >,
    mut text_q: ParamSet<(
        Query<&mut Text, With<HubInspectorTitleText>>,
        Query<&mut Text, With<HubInspectorStatsText>>,
        Query<&mut Text, With<HubInspectorGarrisonText>>,
        Query<&mut Text, With<HubInspectorUpgradeText>>,
        Query<&mut Text, With<HubInspectorRepairText>>,
    )>,
    mut btn_q: ParamSet<(
        Query<&mut UiButtonStyle, With<HubInspectorUpgradeButton>>,
        Query<(&mut UiButtonStyle, &mut Node), With<HubInspectorAssignButton>>,
        Query<&mut UiButtonStyle, With<HubInspectorRecallButton>>,
        Query<
            (&mut UiButtonStyle, &mut Node),
            (
                With<HubInspectorRepairButton>,
                Without<HubInspectorCard>,
                Without<HubInspectorAssignButton>,
            ),
        >,
    )>,
) {
    let selected_hub = if *control_mode == ControlMode::TacticalCommand {
        fleet_selection.selected_hub_id.and_then(|id| {
            hubs_q
                .iter()
                .find(|(h, hp, _)| h.structure_id == id && !is_destroyed(hp.current))
        })
    } else {
        None
    };

    let Ok(mut card_node) = card_q.single_mut() else {
        return;
    };

    let Some((hub, hp, sh)) = selected_hub else {
        if card_node.display != Display::None {
            card_node.display = Display::None;
        }
        return;
    };

    if card_node.display != Display::Flex {
        card_node.display = Display::Flex;
    }
    let target_bottom = Val::Px(settings.hud.minimap_size.inspector_bottom_offset());
    if card_node.bottom != target_bottom {
        card_node.bottom = target_bottom;
    }

    let bot_cap = hub_bot_cap(hub.tier);
    let active_bots = bots_q
        .iter()
        .filter(|(b, bhp)| b.hub_structure_id == hub.structure_id && !is_destroyed(bhp.current))
        .count();

    let (mut gar_v, mut gar_a, mut gar_f) = (0u32, 0u32, 0u32);
    for (unit, uhp) in &fleet_q {
        if is_destroyed(uhp.current) {
            continue;
        }
        if matches!(
            unit.assignment,
            FleetAssignment::Garrison { hub_id, .. } if hub_id == hub.structure_id
        ) {
            match unit.kind {
                FleetUnitKind::VanguardInterceptor => gar_v += 1,
                FleetUnitKind::AegisSupportDrone => gar_a += 1,
                FleetUnitKind::SiegeFrigate => gar_f += 1,
            }
        }
    }
    let gar_total = gar_v + gar_a + gar_f;

    if cache.title_tier != Some(hub.tier)
        && let Ok(mut title) = text_q.p0().single_mut()
    {
        cache.title_tier = Some(hub.tier);
        let next = format!("MINING HUB (TIER {} / {})", hub.tier, MAX_MINING_HUB_TIER);
        set_text_if_changed(&mut title, &next);
    }
    let stats_key = (
        active_bots,
        bot_cap,
        hp.current.round().max(0.0) as u32,
        hp.max.round().max(0.0) as u32,
        sh.current.round().max(0.0) as u32,
        sh.max.round().max(0.0) as u32,
    );
    if cache.stats_key != Some(stats_key)
        && let Ok(mut stats) = text_q.p1().single_mut()
    {
        cache.stats_key = Some(stats_key);
        let next = format!(
            "Bots: {} / {}  •  HP: {}/{}  •  SHD: {}/{}",
            active_bots, bot_cap, stats_key.2, stats_key.3, stats_key.4, stats_key.5
        );
        set_text_if_changed(&mut stats, &next);
    }
    let gar_key = (gar_v, gar_a, gar_f);
    if cache.garrison_key != Some(gar_key)
        && let Ok(mut gtext) = text_q.p2().single_mut()
    {
        cache.garrison_key = Some(gar_key);
        let noun = if gar_total == 1 { "ship" } else { "ships" };
        let next = format!("Garrison: {gar_total} {noun} ({gar_v}V / {gar_a}A / {gar_f}F)");
        set_text_if_changed(&mut gtext, &next);
    }

    let can_upgrade = if hub.tier >= MAX_MINING_HUB_TIER {
        false
    } else if let Some(cost) = mining_hub_upgrade_cost(hub.tier + 1) {
        progression.credits >= cost.credits
            && progression.scrap >= cost.scrap
            && progression.ore >= cost.ore
    } else {
        false
    };

    if cache.upgrade_tier != Some(hub.tier)
        && let Ok(mut utext) = text_q.p3().single_mut()
    {
        cache.upgrade_tier = Some(hub.tier);
        let upg_label = if hub.tier >= MAX_MINING_HUB_TIER {
            "MAX TIER".to_string()
        } else if let Some(cost) = mining_hub_upgrade_cost(hub.tier + 1) {
            format!(
                "UPGRADE TO TIER {} ({}C / {}S / {} Ore)",
                hub.tier + 1,
                format_credits_short(cost.credits),
                cost.scrap,
                cost.ore
            )
        } else {
            "MAX TIER".to_string()
        };
        set_text_if_changed(&mut utext, &upg_label);
    }
    if let Ok(mut style) = btn_q.p0().single_mut() {
        let next = if can_upgrade {
            UiButtonStyle::amber()
        } else {
            UiButtonStyle::disabled()
        };
        if *style != next {
            *style = next;
        }
    }
    if let Ok((mut style, mut node)) = btn_q.p1().single_mut() {
        let has_selected = !fleet_selection.selected_unit_ids.is_empty();
        let next_disp = if has_selected {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != next_disp {
            node.display = next_disp;
        }
        let next_style = if has_selected {
            UiButtonStyle::primary()
        } else {
            UiButtonStyle::disabled()
        };
        if *style != next_style {
            *style = next_style;
        }
    }
    if let Ok(mut style) = btn_q.p2().single_mut() {
        let next = if gar_total > 0 {
            UiButtonStyle::subtle()
        } else {
            UiButtonStyle::disabled()
        };
        if *style != next {
            *style = next;
        }
    }

    let damaged = hp.current < hp.max - 1.0;
    let (r_credits, r_scrap) = if damaged {
        calculate_structure_repair_cost(
            hp.current,
            hp.max,
            MINING_HUB_CREDIT_COST,
            MINING_HUB_SCRAP_COST,
        )
    } else {
        (0, 0)
    };
    if let Ok((mut rstyle, mut rnode)) = btn_q.p3().single_mut() {
        let next_disp = if damaged {
            Display::Flex
        } else {
            Display::None
        };
        if rnode.display != next_disp {
            rnode.display = next_disp;
        }
        let affordable = progression.credits >= r_credits && progression.scrap >= r_scrap;
        let next_style = if affordable {
            UiButtonStyle::emerald()
        } else {
            UiButtonStyle::disabled()
        };
        if *rstyle != next_style {
            *rstyle = next_style;
        }
    }
    if damaged {
        let repair_key = (r_credits, r_scrap);
        if cache.repair_key != Some(repair_key)
            && let Ok(mut rtext) = text_q.p4().single_mut()
        {
            cache.repair_key = Some(repair_key);
            let label = format!(
                "REPAIR ({} C + {} Scrap)",
                format_credits_short(r_credits),
                r_scrap
            );
            set_text_if_changed(&mut rtext, &label);
        }
    }
}
