//! Floating world-space damage, loot, ore, and production text VFX.

use bevy::prelude::*;
use bevy::text::FontSize;
use domain::config::laser_ammo_stats;
use domain::loot::LootKind;
use domain::models::LaserAmmoType;
use sim::{
    AlienHitMessage, FactoryCycleCompletedMessage, LootCollectedMessage, OreDepositedMessage,
    SectorScoped,
};

use crate::settings::AppSettings;

use super::{FloatingTextVfx, MAX_ACTIVE_FLOATING_TEXT, VfxRng};

pub(super) fn spawn_ore_deposit_vfx_system(
    mut commands: Commands,
    settings: Res<AppSettings>,
    texts_q: Query<(), With<FloatingTextVfx>>,
    mut ore_msgs: MessageReader<OreDepositedMessage>,
    mut factory_msgs: MessageReader<FactoryCycleCompletedMessage>,
) {
    if !settings.show_damage_numbers {
        ore_msgs.clear();
        factory_msgs.clear();
        return;
    }
    let mut text_budget = MAX_ACTIVE_FLOATING_TEXT.saturating_sub(texts_q.iter().len());
    for msg in ore_msgs.read() {
        if msg.amount == 0 || text_budget == 0 {
            continue;
        }
        text_budget -= 1;
        let start_pos = msg.hub_pos + Vec2::new(0.0, 52.0);
        let color = Color::srgb(0.98, 0.84, 0.34);
        commands.spawn((
            SectorScoped,
            FloatingTextVfx {
                start_pos,
                drift_x: 0.0,
                rise_distance: 46.0,
                elapsed: 0.0,
                duration: 0.95,
                base_color: color,
            },
            Text2d::new(format!("+{} ORE", msg.amount)),
            TextFont {
                font_size: FontSize::Px(13.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(start_pos.x, start_pos.y, 19.0),
        ));
    }
    for msg in factory_msgs.read() {
        if msg.from_offscreen || msg.summary.is_empty() || text_budget == 0 {
            continue;
        }
        text_budget -= 1;
        let start_pos = msg.pos + Vec2::new(0.0, 44.0);
        let color = match msg.kind {
            domain::industry::FactoryKind::ScrapSmelter => Color::srgb(1.0, 0.72, 0.34),
            domain::industry::FactoryKind::MunitionsForge => Color::srgb(0.55, 0.92, 1.0),
            domain::industry::FactoryKind::FleetShipyard => Color::srgb(0.45, 1.0, 0.72),
        };
        commands.spawn((
            SectorScoped,
            FloatingTextVfx {
                start_pos,
                drift_x: 0.0,
                rise_distance: 48.0,
                elapsed: 0.0,
                duration: 1.05,
                base_color: color,
            },
            Text2d::new(msg.summary.clone()),
            TextFont {
                font_size: FontSize::Px(13.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(start_pos.x, start_pos.y, 19.0),
        ));
    }
}

pub(super) fn spawn_damage_number(
    commands: &mut Commands,
    rng: &mut VfxRng,
    msg: &AlienHitMessage,
) {
    let dmg_int = msg.damage.round().max(1.0) as u32;
    let high_impact = msg.damage >= 2_200.0;

    // Non-HDR sRGB colors (<= 0.98) keep digits razor-sharp under HDR Bloom.
    let (label, color, font_px) = if msg.ammo_type == LaserAmmoType::Sab {
        let text = if msg.shield_damage >= 1.0 {
            format!(
                "+{} SHD",
                format_with_commas(msg.shield_damage.round() as u32)
            )
        } else {
            format_with_commas(dmg_int)
        };
        (
            text,
            Color::srgb(0.84, 0.50, 0.98),
            if high_impact { 16.5 } else { 13.5 },
        )
    } else if msg.ammo_type == LaserAmmoType::Acid && msg.damage < 600.0 {
        (
            format_with_commas(dmg_int),
            Color::srgb(0.45, 0.96, 0.42),
            12.5,
        )
    } else if high_impact {
        (
            format!("{}!", format_with_commas(dmg_int)),
            Color::srgb(0.98, 0.90, 0.44),
            18.0,
        )
    } else if msg.shield_damage > msg.hp_damage {
        (
            format_with_commas(dmg_int),
            Color::srgb(0.56, 0.92, 0.98),
            13.5,
        )
    } else {
        (
            format_with_commas(dmg_int),
            Color::srgb(0.98, 0.84, 0.54),
            13.5,
        )
    };

    let scatter_x = rng.range(-18.0, 18.0);
    let start_pos = msg.position + Vec2::new(scatter_x, 22.0 + rng.range(0.0, 8.0));

    commands.spawn((
        SectorScoped,
        FloatingTextVfx {
            start_pos,
            drift_x: rng.range(-8.0, 8.0),
            rise_distance: if high_impact { 54.0 } else { 42.0 },
            elapsed: 0.0,
            duration: 0.68,
            base_color: color,
        },
        Text2d::new(label),
        TextFont {
            font_size: FontSize::Px(font_px),
            ..default()
        },
        TextColor(color),
        Transform::from_xyz(start_pos.x, start_pos.y, 18.0),
    ));
}

pub(super) fn spawn_loot_popup(
    commands: &mut Commands,
    rng: &mut VfxRng,
    player_pos: Vec2,
    msg: &LootCollectedMessage,
) {
    let mut parts = Vec::new();
    if msg.reward.credits > 0 {
        parts.push(format!("+{} C", format_with_commas(msg.reward.credits)));
    }
    if msg.reward.scrap > 0 {
        parts.push(format!("+{} SCRAP", format_with_commas(msg.reward.scrap)));
    }
    if let Some((ammo_type, qty)) = msg.reward.ammo
        && qty > 0
    {
        parts.push(format!("+{qty} {}", laser_ammo_stats(ammo_type).code));
    }
    if msg.reward.rockets > 0 {
        parts.push(format!("+{} RKT", msg.reward.rockets));
    }
    if parts.is_empty() {
        return;
    }

    let color = match msg.kind {
        LootKind::BonusBox => Color::srgb(0.98, 0.88, 0.42),
        LootKind::CargoDrop => Color::srgb(0.42, 0.96, 0.68),
    };
    let start_pos = player_pos + Vec2::new(rng.range(-10.0, 10.0), 42.0);

    commands.spawn((
        SectorScoped,
        FloatingTextVfx {
            start_pos,
            drift_x: 0.0,
            rise_distance: 52.0,
            elapsed: 0.0,
            duration: 0.95,
            base_color: color,
        },
        Text2d::new(parts.join("  ")),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(color),
        Transform::from_xyz(start_pos.x, start_pos.y, 19.0),
    ));
}

pub(super) fn tick_floating_text_vfx(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut FloatingTextVfx, &mut Transform, &mut TextColor)>,
) {
    let dt = time.delta_secs();
    for (entity, mut vfx, mut transform, mut text_color) in &mut q {
        vfx.elapsed += dt;
        let t = (vfx.elapsed / vfx.duration).clamp(0.0, 1.0);
        // Cubic ease-out vertical rise
        let ease_out = 1.0 - (1.0 - t).powi(3);
        transform.translation.x = vfx.start_pos.x + vfx.drift_x * ease_out;
        transform.translation.y = vfx.start_pos.y + vfx.rise_distance * ease_out;

        // Hold full opacity briefly, then smoothly fade to 0.0
        let alpha = if t < 0.25 {
            1.0
        } else {
            1.0 - ((t - 0.25) / 0.75).clamp(0.0, 1.0)
        };
        text_color.0 = vfx.base_color.with_alpha(alpha);

        if vfx.elapsed >= vfx.duration {
            commands.entity(entity).despawn();
        }
    }
}

fn format_with_commas(value: u32) -> String {
    let s = value.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
