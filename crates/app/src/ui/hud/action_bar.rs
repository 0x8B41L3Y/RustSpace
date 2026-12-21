//! Bottom HUD action bar cooldown sweeps, Auto-Rocket CPU toggle, and ammo 1–5 slots.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::config::laser_ammo_stats;
use domain::models::LaserAmmoType;
use sim::{
    AbilityCooldowns, AmmoStock, DashState, Player, PlayerInput, PlayerLoadout, WorldConfig,
};

use super::super::hex_to_ui_color;
use super::super::theme::{
    CARD_BG, DIM_BORDER, FLASH_AMBER, FLASH_CYAN, UiButtonStyle, UiClickFlash, active_glow_shadow,
};
use super::*;

#[derive(Default)]
pub(in super::super) struct ActionBarTextCache {
    dash_tenths: Option<u32>,
    rocket_key: Option<(u32, u32, bool, bool)>,
    emp_tenths: Option<u32>,
    ammo_counts: [Option<u32>; 5],
    auto_rocket_style_state: Option<(bool, bool)>,
}

#[derive(SystemParam)]
pub(in super::super) struct ActionBarRes<'w> {
    sim_time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    input: Res<'w, PlayerInput>,
    loadout: Res<'w, PlayerLoadout>,
    ammo: Res<'w, AmmoStock>,
    anim: ResMut<'w, HudAnimationState>,
}

type ActionBarTexts<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<DashCooldownText>>,
        Query<'static, 'static, &'static mut Text, With<RocketCooldownText>>,
        Query<'static, 'static, &'static mut Text, With<EmpCooldownText>>,
        Query<'static, 'static, (&'static AmmoSlotLabel, &'static mut Text)>,
    ),
>;

type ActionBarBars<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Node, With<DashCooldownBar>>,
        Query<'static, 'static, &'static mut Node, With<RocketCooldownBar>>,
        Query<'static, 'static, &'static mut Node, With<EmpCooldownBar>>,
    ),
>;

type AmmoSlotBtnQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static AmmoSlotButton,
        &'static mut UiButtonStyle,
        &'static mut UiTransform,
        &'static mut BoxShadow,
    ),
    Without<RocketCooldownTile>,
>;

#[derive(SystemParam)]
pub(in super::super) struct ActionBarTiles<'w, 's> {
    player_q: Query<'w, 's, (&'static DashState, &'static AbilityCooldowns), With<Player>>,
    dash_tile_q: Query<'w, 's, Entity, With<DashCooldownTile>>,
    rocket_tile_q: Query<'w, 's, (Entity, &'static mut UiButtonStyle), With<RocketCooldownTile>>,
    emp_tile_q: Query<'w, 's, Entity, With<EmpCooldownTile>>,
    ammo_btn_q: AmmoSlotBtnQuery<'w, 's>,
}

pub(in super::super) fn update_hud_action_bar_system(
    mut commands: Commands,
    mut res: ActionBarRes,
    mut cache: Local<ActionBarTextCache>,
    mut tiles: ActionBarTiles,
    mut cd_text_q: ActionBarTexts,
    mut cd_bar_q: ActionBarBars,
) {
    if let Ok((dash, abilities)) = tiles.player_q.single() {
        // Dash cooldown sweep + ready flash
        let effective_dash_cd = res.config.dash_cooldown_secs * res.loadout.dash_cooldown_mult();
        let dash_cd = (effective_dash_cd
            - (res.sim_time.elapsed_secs_f64() - dash.last_dash_time) as f32)
            .max(0.0);
        let dash_cooling = dash_cd > 0.05;
        if res.anim.dash_was_cooling
            && !dash_cooling
            && let Ok(tile) = tiles.dash_tile_q.single()
        {
            commands
                .entity(tile)
                .try_insert(UiClickFlash::new(FLASH_CYAN));
        }
        res.anim.dash_was_cooling = dash_cooling;
        if let Ok(mut bar) = cd_bar_q.p0().single_mut() {
            let ratio = if effective_dash_cd > 0.0 {
                (dash_cd / effective_dash_cd).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let next_w = Val::Percent((ratio * 100.0).round());
            if bar.width != next_w {
                bar.width = next_w;
            }
        }
        let dash_tenths = if dash_cooling {
            (dash_cd * 10.0).round() as u32
        } else {
            0
        };
        if cache.dash_tenths != Some(dash_tenths)
            && let Ok(mut text) = cd_text_q.p0().single_mut()
        {
            cache.dash_tenths = Some(dash_tenths);
            if dash_tenths == 0 {
                set_text_if_changed(&mut text, "DASH [Shift]\nREADY");
            } else {
                let next = format!("DASH [Shift]\n{:.1}s", (dash_tenths as f32) * 0.1);
                set_text_if_changed(&mut text, &next);
            }
        }

        // Rocket cooldown sweep + ready flash + integrated Auto-Rocket CPU toggle
        let auto_unlocked = res.loadout.auto_rocket_cpu_unlocked;
        let auto_enabled = res.loadout.auto_rocket_cpu_enabled;
        let rocket_cooling = abilities.rocket_remaining > 0.05;
        if let Ok((tile, mut style)) = tiles.rocket_tile_q.single_mut() {
            if res.anim.rocket_was_cooling && !rocket_cooling {
                commands
                    .entity(tile)
                    .try_insert(UiClickFlash::new(FLASH_AMBER));
            }
            let style_key = (auto_unlocked, auto_enabled);
            if cache.auto_rocket_style_state != Some(style_key) {
                cache.auto_rocket_style_state = Some(style_key);
                *style = if !auto_unlocked {
                    UiButtonStyle {
                        normal_bg: CARD_BG,
                        hover_bg: CARD_BG,
                        pressed_bg: CARD_BG,
                        normal_border: DIM_BORDER,
                        hover_border: DIM_BORDER,
                        disabled: true,
                    }
                } else if auto_enabled {
                    UiButtonStyle::emerald()
                } else {
                    UiButtonStyle::subtle()
                };
            }
        }
        res.anim.rocket_was_cooling = rocket_cooling;
        if let Ok(mut bar) = cd_bar_q.p1().single_mut() {
            let effective_rocket_cd =
                res.config.rocket_cooldown_secs * res.loadout.rocket_cooldown_mult();
            let ratio = if effective_rocket_cd > 0.0 {
                (abilities.rocket_remaining / effective_rocket_cd).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let next_w = Val::Percent((ratio * 100.0).round());
            if bar.width != next_w {
                bar.width = next_w;
            }
        }
        let rocket_tenths = if rocket_cooling {
            (abilities.rocket_remaining * 10.0).round() as u32
        } else {
            0
        };
        let rocket_key = (res.ammo.rockets, rocket_tenths, auto_unlocked, auto_enabled);
        if cache.rocket_key != Some(rocket_key)
            && let Ok(mut text) = cd_text_q.p1().single_mut()
        {
            cache.rocket_key = Some(rocket_key);
            let header = if !auto_unlocked {
                "ROCKET [Space]"
            } else if auto_enabled {
                "ROCKET [R:ON]"
            } else {
                "ROCKET [R:OFF]"
            };
            let next = if rocket_tenths == 0 {
                format!("{header}\n{} READY", res.ammo.rockets)
            } else {
                format!(
                    "{header}\n{} ({:.1}s)",
                    res.ammo.rockets,
                    (rocket_tenths as f32) * 0.1
                )
            };
            set_text_if_changed(&mut text, &next);
        }

        // EMP cooldown sweep + ready flash
        let emp_cooling = abilities.emp_remaining > 0.05;
        if res.anim.emp_was_cooling
            && !emp_cooling
            && let Ok(tile) = tiles.emp_tile_q.single()
        {
            commands
                .entity(tile)
                .try_insert(UiClickFlash::new(FLASH_CYAN));
        }
        res.anim.emp_was_cooling = emp_cooling;
        if let Ok(mut bar) = cd_bar_q.p2().single_mut() {
            let ratio = if res.config.emp_cooldown_secs > 0.0 {
                (abilities.emp_remaining / res.config.emp_cooldown_secs).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let next_w = Val::Percent((ratio * 100.0).round());
            if bar.width != next_w {
                bar.width = next_w;
            }
        }
        let emp_tenths = if emp_cooling {
            (abilities.emp_remaining * 10.0).round() as u32
        } else {
            0
        };
        if cache.emp_tenths != Some(emp_tenths)
            && let Ok(mut text) = cd_text_q.p2().single_mut()
        {
            cache.emp_tenths = Some(emp_tenths);
            if emp_tenths == 0 {
                set_text_if_changed(&mut text, "EMP [E]\nREADY");
            } else {
                let next = format!("EMP [E]\n{:.1}s", (emp_tenths as f32) * 0.1);
                set_text_if_changed(&mut text, &next);
            }
        }
    }

    // Ammo 1–5 glowing selected border, slight upward lift, and switch flash
    let ammo_switched = res.input.selected_ammo != res.anim.last_selected_ammo;
    res.anim.last_selected_ammo = res.input.selected_ammo;

    for (entity, slot, mut style, mut transform, mut shadow) in &mut tiles.ammo_btn_q {
        let selected = slot.0 == res.input.selected_ammo;
        let accent = hex_to_ui_color(laser_ammo_stats(slot.0).color);
        let next_style = UiButtonStyle::ammo_slot(accent, selected);
        if *style != next_style {
            *style = next_style;
        }
        let next_trans = if selected {
            Val2::px(0.0, -3.0)
        } else {
            Val2::ZERO
        };
        if transform.translation != next_trans {
            transform.translation = next_trans;
        }
        let next_shadow = if selected {
            active_glow_shadow(accent)
        } else {
            BoxShadow::default()
        };
        if *shadow != next_shadow {
            *shadow = next_shadow;
        }
        if ammo_switched && selected {
            commands
                .entity(entity)
                .try_insert(UiClickFlash::new(accent));
        }
    }

    for (slot, mut text) in &mut cd_text_q.p3() {
        let (idx, label) = match slot.0 {
            LaserAmmoType::Plasma => (0, "1 PLASMA"),
            LaserAmmoType::Cryo => (1, "2 CRYO"),
            LaserAmmoType::Acid => (2, "3 ACID"),
            LaserAmmoType::Arc => (3, "4 ARC"),
            LaserAmmoType::Sab => (4, "5 SAB"),
        };
        let qty = res.ammo.quantity(slot.0);
        if cache.ammo_counts[idx] != Some(qty) {
            cache.ammo_counts[idx] = Some(qty);
            let next = format!("{label}\n{qty}");
            set_text_if_changed(&mut text, &next);
        }
    }
}
