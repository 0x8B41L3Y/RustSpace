//! HUD telemetry bars, cached status text (zero re-shaping on idle frames),
//! and jump gate proximity prompt.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::{shield_modulator_def, weapon_emitter_def};
use domain::industry::sector_is_contested_for_raids;
use domain::models::{ShieldModulatorId, WeaponEmitterId};
use domain::progression::ShipHullId;
use domain::sector::{SectorId, sector_definition};
use domain::stronghold::sector_is_conquerable;
use sim::{
    ActiveSector, ConquestState, EmpireOverviewCache, EmpireReserveState, FleetUnit, Health,
    JumpGate, MiningHub, Player, PlayerLoadout, PlayerProgression, Position2D, SectorRaidState,
    Shield, SimPaused, WorldConfig, from_bevy_vec2,
};

use super::super::flagship_wing_used_cmd;
use super::super::theme::{EMERALD_BORDER, UiButtonStyle, lerp_color};
use super::*;

#[derive(SystemParam)]
pub(in super::super) struct HudTelemetryRes<'w> {
    real_time: Res<'w, Time>,
    active_sector: Res<'w, ActiveSector>,
    conquest_state: Res<'w, ConquestState>,
    config: Res<'w, WorldConfig>,
    paused: Res<'w, SimPaused>,
    progression: Res<'w, PlayerProgression>,
    loadout: Res<'w, PlayerLoadout>,
    raid_state: Res<'w, SectorRaidState>,
    empire_cache: Res<'w, EmpireOverviewCache>,
    reserve_state: Res<'w, EmpireReserveState>,
    anim: ResMut<'w, HudAnimationState>,
}

type TelemetryHubsQuery<'w, 's> =
    Query<'w, 's, &'static Health, (With<MiningHub>, Without<Player>, Without<FleetUnit>)>;
type ShopNavBtnQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut UiButtonStyle, &'static mut BoxShadow),
    (With<ShopNavButton>, Without<AmmoSlotButton>),
>;

#[derive(SystemParam)]
pub(in super::super) struct HudTelemetryWorld<'w, 's> {
    player_q: Query<'w, 's, (&'static Position2D, &'static Health, &'static Shield), With<Player>>,
    fleet_q: Query<'w, 's, (&'static FleetUnit, &'static Health), Without<Player>>,
    hubs_q: TelemetryHubsQuery<'w, 's>,
    shop_btn_q: ShopNavBtnQuery<'w, 's>,
}

type HudTelemetryTexts<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<HudStatusText>>,
        Query<'static, 'static, &'static mut Text, With<HudHpBarText>>,
        Query<'static, 'static, &'static mut Text, With<HudShieldBarText>>,
        Query<'static, 'static, &'static mut Text, With<HudReactorBarText>>,
        Query<'static, 'static, &'static mut Text, With<ShopNavLabel>>,
        Query<'static, 'static, (&'static mut Text, &'static mut TextColor), With<HudSectorText>>,
        Query<'static, 'static, &'static mut Text, With<HudEmitterText>>,
        Query<'static, 'static, &'static mut Text, With<HudModulatorText>>,
    ),
>;

type HudTelemetryBars<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<
            'static,
            'static,
            (&'static mut Node, &'static mut BackgroundColor),
            With<HudHpBarFill>,
        >,
        Query<'static, 'static, &'static mut Node, With<HudShieldBarFill>>,
        Query<
            'static,
            'static,
            (&'static mut Node, &'static mut BackgroundColor),
            With<HudReactorBarFill>,
        >,
    ),
>;

#[derive(PartialEq, Eq)]
struct HudStatusKey {
    hull: ShipHullId,
    in_base: bool,
    xp: u32,
    credits: u32,
    scrap: u32,
    ore: u32,
    ore_per_min: u32,
    used_cmd: u32,
    max_cmd: u32,
    total_empire_ships: usize,
    supply_cap: usize,
    res_total: usize,
    has_hubs: bool,
    threat_bucket: i32,
}

/// Cached integer/quantized telemetry values to skip `format!(...)` and `Text` mutations on idle frames.
#[derive(Default)]
pub(in super::super) struct HudTelemetryCache {
    hp_pair: Option<(i32, i32)>,
    shield_pair: Option<(i32, i32)>,
    mw_pair: Option<(i32, i32)>,
    sector: Option<SectorId>,
    emitter: Option<WeaponEmitterId>,
    modulator: Option<ShieldModulatorId>,
    status_key: Option<HudStatusKey>,
    pulse_time: f32,
}

pub(in super::super) fn update_hud_telemetry_bars_system(
    mut res: HudTelemetryRes,
    mut cache: Local<HudTelemetryCache>,
    mut world: HudTelemetryWorld,
    mut text_q: HudTelemetryTexts,
    mut bar_q: HudTelemetryBars,
) {
    let dt = res.real_time.delta_secs();
    if !res.paused.0 {
        cache.pulse_time += dt;
    }
    let elapsed = cache.pulse_time;
    let bar_smooth = 1.0 - (-12.0 * dt).exp();

    let Ok((pos, hp, shield)) = world.player_q.single() else {
        return;
    };

    let target_hp = if hp.max > 0.0 {
        (hp.current / hp.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let target_sh = if shield.max > 0.0 {
        (shield.current / shield.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cap = res.loadout.max_power_capacity();
    let target_mw = if cap > 0.0 {
        (res.loadout.stats.total_power_draw / cap).clamp(0.0, 1.0)
    } else {
        0.0
    };

    res.anim.hp_ratio += (target_hp - res.anim.hp_ratio) * bar_smooth;
    res.anim.shield_ratio += (target_sh - res.anim.shield_ratio) * bar_smooth;
    res.anim.reactor_ratio += (target_mw - res.anim.reactor_ratio) * bar_smooth;

    // Hull HP bar (flashes red below 25%)
    if let Ok((mut node, mut bg)) = bar_q.p0().single_mut() {
        let next_w = Val::Percent((res.anim.hp_ratio * 1000.0).round() * 0.1);
        if node.width != next_w {
            node.width = next_w;
        }
        let next_bg = if target_hp < 0.25 {
            let pulse = 0.5 + 0.5 * (elapsed * 12.0).sin();
            lerp_color(
                Color::srgb(0.85, 0.14, 0.16),
                Color::srgb(1.0, 0.38, 0.35),
                pulse,
            )
        } else {
            Color::srgb(0.22, 0.90, 0.45)
        };
        if bg.0 != next_bg {
            bg.0 = next_bg;
        }
    }
    let hp_key = (hp.current.round() as i32, hp.max.round() as i32);
    if cache.hp_pair != Some(hp_key)
        && let Ok(mut text) = text_q.p1().single_mut()
    {
        cache.hp_pair = Some(hp_key);
        let next = format!("{} / {}", hp_key.0, hp_key.1);
        set_text_if_changed(&mut text, &next);
    }

    // Shield bar
    if let Ok(mut node) = bar_q.p1().single_mut() {
        let next_w = Val::Percent((res.anim.shield_ratio * 1000.0).round() * 0.1);
        if node.width != next_w {
            node.width = next_w;
        }
    }
    let sh_key = (shield.current.round() as i32, shield.max.round() as i32);
    if cache.shield_pair != Some(sh_key)
        && let Ok(mut text) = text_q.p2().single_mut()
    {
        cache.shield_pair = Some(sh_key);
        let next = format!("{} / {}", sh_key.0, sh_key.1);
        set_text_if_changed(&mut text, &next);
    }

    // Reactor Grid MW bar (amber >80%, red at 100%)
    if let Ok((mut node, mut bg)) = bar_q.p2().single_mut() {
        let next_w = Val::Percent((res.anim.reactor_ratio * 1000.0).round() * 0.1);
        if node.width != next_w {
            node.width = next_w;
        }
        let next_bg = if target_mw >= 0.999 {
            Color::srgb(1.0, 0.26, 0.28)
        } else if target_mw > 0.80 {
            Color::srgb(1.0, 0.72, 0.20)
        } else {
            Color::srgb(0.55, 0.45, 1.0)
        };
        if bg.0 != next_bg {
            bg.0 = next_bg;
        }
    }
    let mw_key = (
        res.loadout.stats.total_power_draw.round() as i32,
        cap.round() as i32,
    );
    if cache.mw_pair != Some(mw_key)
        && let Ok(mut text) = text_q.p3().single_mut()
    {
        cache.mw_pair = Some(mw_key);
        let next = format!("{} / {} MW", mw_key.0, mw_key.1);
        set_text_if_changed(&mut text, &next);
    }

    // Sector header (cached by SectorId)
    let active_sec = res.active_sector.current;
    if cache.sector != Some(active_sec)
        && let Ok((mut text, mut color)) = text_q.p5().single_mut()
    {
        cache.sector = Some(active_sec);
        let sector_def = sector_definition(active_sec);
        let sector_header = format!(
            "SECTOR {}: {}",
            active_sec.number(),
            sector_def.name.to_uppercase()
        );
        let sector_color = match active_sec {
            SectorId::FrontierBay => Color::srgb(0.35, 0.92, 1.0),
            SectorId::AmberBelt => Color::srgb(1.0, 0.76, 0.30),
            SectorId::CrimsonRift => Color::srgb(1.0, 0.35, 0.62),
            SectorId::DefenseGate => Color::srgb(1.0, 0.85, 0.38),
        };
        set_text_if_changed(&mut text, &sector_header);
        if color.0 != sector_color {
            color.0 = sector_color;
        }
    }

    // Active Weapon Emitter & Shield Modulator pills (quantized/cached)
    let active_emitter = res.loadout.active_weapon_emitter;
    if cache.emitter != Some(active_emitter)
        && let Ok(mut text) = text_q.p6().single_mut()
    {
        cache.emitter = Some(active_emitter);
        let next = format!(
            "EMIT: {} [Q]",
            weapon_emitter_def(active_emitter).name.to_uppercase()
        );
        set_text_if_changed(&mut text, &next);
    }

    let active_modulator = res.loadout.active_shield_modulator;
    if cache.modulator != Some(active_modulator)
        && let Ok(mut text) = text_q.p7().single_mut()
    {
        cache.modulator = Some(active_modulator);
        let next = format!(
            "MOD: {}",
            shield_modulator_def(active_modulator).name.to_uppercase()
        );
        set_text_if_changed(&mut text, &next);
    }

    // Telemetry footer line (quantized key avoids per-frame `format!` allocations on idle frames)
    let in_base = res.config.is_in_safe_zone(from_bevy_vec2(pos.0));
    let used_cmd = flagship_wing_used_cmd(world.fleet_q.iter());
    let max_cmd = res.loadout.command_capacity();
    let eco = &res.empire_cache.economy;
    let total_ore_per_min = eco.ore_produced_per_min.round().max(0.0) as u32;
    let has_active_outpost = world.hubs_q.iter().any(|hhp| !is_destroyed(hhp.current));
    let threat_bucket =
        if sector_is_conquerable(active_sec) && res.conquest_state.is_liberated(active_sec) {
            -2
        } else if sector_is_contested_for_raids(active_sec) && has_active_outpost {
            res.raid_state
                .threat_for(active_sec)
                .clamp(0.0, 100.0)
                .round() as i32
        } else {
            -1
        };
    let total_empire_ships = eco
        .total_fleet_ships
        .saturating_add(res.reserve_state.pool.total());
    let supply_cap = eco.global_supply_cap;
    let res_total = res.reserve_state.pool.total();
    let status_key = HudStatusKey {
        hull: res.loadout.active_hull,
        in_base,
        xp: res.progression.xp,
        credits: res.progression.credits,
        scrap: res.progression.scrap,
        ore: res.progression.ore,
        ore_per_min: total_ore_per_min,
        used_cmd,
        max_cmd,
        total_empire_ships,
        supply_cap,
        res_total,
        has_hubs: eco.total_hubs > 0,
        threat_bucket,
    };

    if cache.status_key.as_ref() != Some(&status_key)
        && let Ok(mut text) = text_q.p0().single_mut()
    {
        let ore_rate_suffix = if total_ore_per_min > 0 {
            format!(" (+{total_ore_per_min} ORE/min)")
        } else {
            String::new()
        };
        let threat_line = match threat_bucket {
            -2 => "\nSECTOR LIBERATED ✓ (RAIDS SUPPRESSED)".to_string(),
            -1 => String::new(),
            pct => format!("\nOUTPOST THREAT: {pct}%"),
        };
        let supply_suffix = if total_empire_ships > 0 || status_key.has_hubs {
            format!("  |  Supply: {total_empire_ships}/{supply_cap} (Res: {res_total})")
        } else {
            String::new()
        };
        let next = format!(
            "Hull: {}{}\nXP: {}  |  {} C  |  Scrap: {}  |  Ore: {}{}\nFleet: {} / {} CMD{}{}",
            res.loadout.active_hull_def().name,
            if in_base { "  |  [DOCKED]" } else { "" },
            res.progression.xp,
            res.progression.credits,
            res.progression.scrap,
            res.progression.ore,
            ore_rate_suffix,
            used_cmd,
            max_cmd,
            supply_suffix,
            threat_line,
        );
        cache.status_key = Some(status_key);
        set_text_if_changed(&mut text, &next);
    }

    // SHOP [B] pulsing emerald dock indicator
    if let Ok(mut label) = text_q.p4().single_mut() {
        let expected = if in_base {
            "SHOP [B] • DOCKED"
        } else {
            "SHOP [B]"
        };
        set_text_if_changed(&mut label, expected);
    }
    if let Ok((mut style, mut shadow)) = world.shop_btn_q.single_mut() {
        if in_base {
            let pulse = 0.55 + 0.45 * (elapsed * 4.5).sin();
            style.normal_bg = Color::srgba(0.08, 0.28 + 0.08 * pulse, 0.18 + 0.06 * pulse, 0.96);
            style.normal_border =
                Color::srgba(0.20, 0.90 + 0.10 * pulse, 0.55, 0.70 + 0.30 * pulse);
            *shadow = BoxShadow::new(
                Color::srgba(0.20, 1.0, 0.60, 0.25 + 0.30 * pulse),
                Val::Px(0.0),
                Val::Px(0.0),
                Val::Px(1.0),
                Val::Px(10.0),
            );
        } else {
            let mut next_style = UiButtonStyle::emerald();
            next_style.normal_border = EMERALD_BORDER.with_alpha(0.65);
            if *style != next_style {
                *style = next_style;
            }
            let default_shadow = BoxShadow::default();
            if *shadow != default_shadow {
                *shadow = default_shadow;
            }
        }
    }
}

pub(in super::super) fn update_jump_gate_prompt_system(
    player_q: Query<&Position2D, With<Player>>,
    gates_q: Query<(Entity, &Position2D, &JumpGate), Without<Player>>,
    mut pill_q: Query<&mut Node, With<JumpGatePromptPill>>,
    mut text_q: Query<&mut Text, With<JumpGatePromptText>>,
    mut last_gate: Local<Option<Entity>>,
) {
    let Ok(mut pill_node) = pill_q.single_mut() else {
        return;
    };

    let nearby_gate = player_q.single().ok().and_then(|p_pos| {
        gates_q
            .iter()
            .find(|(_, g_pos, gate)| p_pos.0.distance(g_pos.0) <= gate.radius)
            .map(|(entity, _, gate)| (entity, gate))
    });

    if let Some((gate_entity, gate)) = nearby_gate {
        if pill_node.display != Display::Flex {
            pill_node.display = Display::Flex;
        }
        if *last_gate != Some(gate_entity)
            && let Ok(mut text) = text_q.single_mut()
        {
            *last_gate = Some(gate_entity);
            let label = format!("[J] {}", gate.label);
            set_text_if_changed(&mut text, &label);
        }
    } else {
        *last_gate = None;
        if pill_node.display != Display::None {
            pill_node.display = Display::None;
        }
    }
}
