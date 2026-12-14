//! Top-of-screen centered Boss HUD Bar: displays Boss Name, Phase tag, Shield & HP bars,
//! Phase 2 Shield Lockdown pylon counter, and dynamically avoids top banners.

use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::boss::{BOSS_PYLON_COUNT, BossPhase, boss_profile};
use domain::combat::is_destroyed;
use sim::{Boss, BossShieldPylon, Health, Shield};

use super::super::theme::{PANEL_BG, panel_shadow};
use super::{DefenseWaveBanner, RaidAlertBanner, set_text_if_changed};

#[derive(Component)]
pub(in super::super) struct BossHudBarRoot;

#[derive(Component)]
pub(in super::super) struct BossHudNameText;

#[derive(Component)]
pub(in super::super) struct BossHudPhaseText;

#[derive(Component)]
pub(in super::super) struct BossHudShieldFill;

#[derive(Component)]
pub(in super::super) struct BossHudHpFill;

#[derive(Component)]
pub(in super::super) struct BossHudShieldText;

#[derive(Component)]
pub(in super::super) struct BossHudHpText;

#[derive(Default, PartialEq, Eq)]
pub(in super::super) struct BossHudCache {
    visible: bool,
    top_px: u32,
    hp_pct: u32,
    sh_pct: u32,
    hp_int: u32,
    hp_max_int: u32,
    sh_int: u32,
    sh_max_int: u32,
    phase_key: u8,
    live_pylons: usize,
    boss_name: &'static str,
}

pub(in super::super) fn spawn_boss_hud_bar(commands: &mut Commands) {
    commands
        .spawn((
            BossHudBarRoot,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                top: Val::Px(52.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|center| {
            center
                .spawn((
                    Pickable::IGNORE,
                    Node {
                        width: Val::Px(480.0),
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(Color::srgba(1.0, 0.35, 0.30, 0.90)),
                    panel_shadow(),
                ))
                .with_children(|panel| {
                    panel
                        .spawn((
                            Pickable::IGNORE,
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Row,
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                        ))
                        .with_children(|header| {
                            header.spawn((
                                BossHudNameText,
                                Pickable::IGNORE,
                                Text::new("AMBER OVERSEER"),
                                TextFont {
                                    font_size: FontSize::Px(13.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.78, 0.32)),
                            ));
                            header.spawn((
                                BossHudPhaseText,
                                Pickable::IGNORE,
                                Text::new("PHASE 1"),
                                TextFont {
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.55, 0.45)),
                            ));
                        });

                    // Shield bar
                    panel
                        .spawn((
                            Pickable::IGNORE,
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(11.0),
                                border_radius: BorderRadius::all(Val::Px(3.0)),
                                overflow: Overflow::clip(),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.06, 0.08, 0.14, 0.92)),
                        ))
                        .with_children(|bar| {
                            bar.spawn((
                                BossHudShieldFill,
                                Pickable::IGNORE,
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    bottom: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.20, 0.75, 1.0)),
                            ));
                            bar.spawn((
                                BossHudShieldText,
                                Pickable::IGNORE,
                                Text::new("SHD 50,000 / 50,000"),
                                TextFont {
                                    font_size: FontSize::Px(9.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.92, 0.98, 1.0)),
                            ));
                        });

                    // HP bar
                    panel
                        .spawn((
                            Pickable::IGNORE,
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(14.0),
                                border_radius: BorderRadius::all(Val::Px(3.0)),
                                overflow: Overflow::clip(),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.10, 0.04, 0.05, 0.94)),
                        ))
                        .with_children(|bar| {
                            bar.spawn((
                                BossHudHpFill,
                                Pickable::IGNORE,
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(0.0),
                                    top: Val::Px(0.0),
                                    bottom: Val::Px(0.0),
                                    width: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgb(0.92, 0.22, 0.26)),
                            ));
                            bar.spawn((
                                BossHudHpText,
                                Pickable::IGNORE,
                                Text::new("HP 90,000 / 90,000"),
                                TextFont {
                                    font_size: FontSize::Px(10.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.96, 0.96)),
                            ));
                        });
                });
        });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(in super::super) fn update_boss_hud_bar_system(
    time: Res<Time>,
    mut cache: Local<BossHudCache>,
    boss_q: Query<(Entity, &Boss, &Health, &Shield)>,
    pylon_q: Query<(&BossShieldPylon, &Health)>,
    banner_q: Query<
        &Node,
        (
            Or<(With<DefenseWaveBanner>, With<RaidAlertBanner>)>,
            Without<BossHudBarRoot>,
            Without<BossHudShieldFill>,
            Without<BossHudHpFill>,
        ),
    >,
    mut root_q: Query<
        &mut Node,
        (
            With<BossHudBarRoot>,
            Without<BossHudShieldFill>,
            Without<BossHudHpFill>,
        ),
    >,
    mut fills_q: ParamSet<(
        Query<(&mut Node, &mut BackgroundColor), With<BossHudShieldFill>>,
        Query<(&mut Node, &mut BackgroundColor), With<BossHudHpFill>>,
    )>,
    mut texts_q: ParamSet<(
        Query<(&mut Text, &mut TextColor), With<BossHudNameText>>,
        Query<(&mut Text, &mut TextColor), With<BossHudPhaseText>>,
        Query<&mut Text, With<BossHudShieldText>>,
        Query<&mut Text, With<BossHudHpText>>,
    )>,
) {
    let Ok(mut root_node) = root_q.single_mut() else {
        return;
    };

    let live_boss = boss_q
        .iter()
        .find(|(_, _, hp, _)| !is_destroyed(hp.current));

    let Some((boss_entity, boss, hp, sh)) = live_boss else {
        if cache.visible {
            root_node.display = Display::None;
            cache.visible = false;
        }
        return;
    };

    let any_top_banner = banner_q.iter().any(|n| n.display != Display::None);
    let target_top_px = if any_top_banner { 92 } else { 52 };

    if !cache.visible {
        root_node.display = Display::Flex;
        cache.visible = true;
    }
    if cache.top_px != target_top_px {
        root_node.top = Val::Px(target_top_px as f32);
        cache.top_px = target_top_px;
    }

    let prof = boss_profile(boss.profile);
    let live_pylons = pylon_q
        .iter()
        .filter(|(p, php)| p.boss_entity == boss_entity && !is_destroyed(php.current))
        .count();

    let hp_ratio = if hp.max > 0.0 {
        (hp.current / hp.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sh_ratio = if sh.max > 0.0 {
        (sh.current / sh.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let hp_pct = (hp_ratio * 100.0).round() as u32;
    let sh_pct = (sh_ratio * 100.0).round() as u32;
    let hp_int = hp.current.round().max(0.0) as u32;
    let hp_max_int = hp.max.round().max(0.0) as u32;
    let sh_int = sh.current.round().max(0.0) as u32;
    let sh_max_int = sh.max.round().max(0.0) as u32;

    let phase_key = match (boss.phase, boss.is_invulnerable()) {
        (BossPhase::Phase1Pressure, _) => 1,
        (BossPhase::Phase2ShieldLockdown, true) => 2,
        (BossPhase::Phase2ShieldLockdown, false) => 3,
        (BossPhase::Phase3Overdrive, _) => 4,
    };

    if let Ok((mut fill_node, mut fill_color)) = fills_q.p0().single_mut() {
        fill_node.width = Val::Percent(sh_ratio * 100.0);
        if boss.is_invulnerable() {
            let pulse = 0.5 + 0.5 * (time.elapsed_secs() * 7.0).sin();
            fill_color.0 = Color::srgb(0.85 + 0.15 * pulse, 0.72 + 0.18 * pulse, 0.25);
        } else {
            fill_color.0 = Color::srgb(0.20, 0.75, 1.0);
        }
    }

    if let Ok((mut fill_node, mut fill_color)) = fills_q.p1().single_mut() {
        fill_node.width = Val::Percent(hp_ratio * 100.0);
        fill_color.0 = if boss.is_invulnerable() {
            Color::srgb(0.65, 0.58, 0.28)
        } else if boss.phase == BossPhase::Phase3Overdrive {
            Color::srgb(1.0, 0.22, 0.42)
        } else {
            Color::srgb(0.92, 0.22, 0.26)
        };
    }

    if cache.boss_name != prof.name
        || cache.phase_key != phase_key
        || cache.live_pylons != live_pylons
    {
        if let Ok((mut name_t, mut name_c)) = texts_q.p0().single_mut() {
            set_text_if_changed(&mut name_t, prof.name);
            name_c.0 = Color::srgb(
                (prof.primary_color_rgb[0] * 0.45).clamp(0.4, 1.0),
                (prof.primary_color_rgb[1] * 0.45).clamp(0.4, 1.0),
                (prof.primary_color_rgb[2] * 0.45).clamp(0.4, 1.0),
            );
        }
        if let Ok((mut phase_t, mut phase_c)) = texts_q.p1().single_mut() {
            let (label, color) = match phase_key {
                1 => ("PHASE 1".to_string(), Color::srgb(1.0, 0.68, 0.35)),
                2 => (
                    format!("PHASE 2 • DESTROY SHIELD PYLONS ({live_pylons}/{BOSS_PYLON_COUNT})"),
                    Color::srgb(1.0, 0.90, 0.32),
                ),
                3 => (
                    "PHASE 2 • BARRIER SHATTERED".to_string(),
                    Color::srgb(0.45, 0.96, 1.0),
                ),
                _ => (
                    "PHASE 3 • OVERDRIVE".to_string(),
                    Color::srgb(1.0, 0.32, 0.52),
                ),
            };
            set_text_if_changed(&mut phase_t, &label);
            phase_c.0 = color;
        }
        cache.boss_name = prof.name;
        cache.phase_key = phase_key;
        cache.live_pylons = live_pylons;
    }

    if cache.sh_int != sh_int || cache.sh_max_int != sh_max_int || cache.sh_pct != sh_pct {
        if let Ok(mut t) = texts_q.p2().single_mut() {
            let label = if boss.is_invulnerable() {
                format!("SHIELD LOCKED • {sh_int} / {sh_max_int}")
            } else {
                format!("SHD {sh_int} / {sh_max_int}")
            };
            set_text_if_changed(&mut t, &label);
        }
        cache.sh_int = sh_int;
        cache.sh_max_int = sh_max_int;
        cache.sh_pct = sh_pct;
    }

    if cache.hp_int != hp_int || cache.hp_max_int != hp_max_int || cache.hp_pct != hp_pct {
        if let Ok(mut t) = texts_q.p3().single_mut() {
            let label = format!("HP {hp_int} / {hp_max_int} ({hp_pct}%)");
            set_text_if_changed(&mut t, &label);
        }
        cache.hp_int = hp_int;
        cache.hp_max_int = hp_max_int;
        cache.hp_pct = hp_pct;
    }
}
