//! Top-of-screen centered Boss HUD Bar: displays Boss Name, Phase tag, Shield & HP bars,
//! Phase 2 Shield Lockdown pylon counter, and dynamically avoids top banners.

use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::boss::{BOSS_PYLON_COUNT, BossPhase, boss_profile};
use domain::combat::is_destroyed;
use domain::stronghold::stronghold_profile;
use sim::{
    Boss, BossShieldPylon, Health, Player, Position2D, Shield, SimPaused, StrongholdCore,
    StrongholdShieldPylon,
};

use super::super::theme::{PANEL_BG, panel_shadow};
use super::set_text_if_changed;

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
    hp_pct: u32,
    sh_pct: u32,
    hp_int: u32,
    hp_max_int: u32,
    sh_int: u32,
    sh_max_int: u32,
    phase_key: u8,
    live_pylons: usize,
    boss_name: &'static str,
    invulnerable: bool,
    overdrive: bool,
}

impl BossHudCache {
    #[inline]
    #[must_use]
    pub(crate) fn shield_text_dirty(
        &self,
        sh_int: u32,
        sh_max_int: u32,
        sh_pct: u32,
        invulnerable: bool,
    ) -> bool {
        self.sh_int != sh_int
            || self.sh_max_int != sh_max_int
            || self.sh_pct != sh_pct
            || self.invulnerable != invulnerable
    }
}

pub(in super::super) fn spawn_boss_hud_bar(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            BossHudBarRoot,
            Pickable::IGNORE,
            Node {
                display: Display::None,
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
}

type BossHudRootFilter = (
    With<BossHudBarRoot>,
    Without<BossHudShieldFill>,
    Without<BossHudHpFill>,
);
type BossHudShieldFillQ<'w, 's> =
    Query<'w, 's, (&'static mut Node, &'static mut BackgroundColor), With<BossHudShieldFill>>;
type BossHudHpFillQ<'w, 's> =
    Query<'w, 's, (&'static mut Node, &'static mut BackgroundColor), With<BossHudHpFill>>;
type BossHudNameTextQ<'w, 's> =
    Query<'w, 's, (&'static mut Text, &'static mut TextColor), With<BossHudNameText>>;
type BossHudPhaseTextQ<'w, 's> =
    Query<'w, 's, (&'static mut Text, &'static mut TextColor), With<BossHudPhaseText>>;
type BossHudShieldTextQ<'w, 's> = Query<'w, 's, &'static mut Text, With<BossHudShieldText>>;
type BossHudHpTextQ<'w, 's> = Query<'w, 's, &'static mut Text, With<BossHudHpText>>;

#[derive(bevy::ecs::system::SystemParam)]
pub(in super::super) struct BossHudWorldQueries<'w, 's> {
    time: Res<'w, Time>,
    paused: Res<'w, SimPaused>,
    boss_q: Query<'w, 's, (Entity, &'static Boss, &'static Health, &'static Shield)>,
    pylon_q: Query<'w, 's, (&'static BossShieldPylon, &'static Health)>,
    player_q: Query<'w, 's, &'static Position2D, With<Player>>,
    sh_core_q: Query<
        'w,
        's,
        (
            &'static StrongholdCore,
            &'static Position2D,
            &'static Health,
            &'static Shield,
        ),
    >,
    sh_pylon_q: Query<'w, 's, (&'static StrongholdShieldPylon, &'static Health)>,
}

pub(in super::super) fn update_boss_hud_bar_system(
    mut pulse_time: Local<f32>,
    mut cache: Local<BossHudCache>,
    world_q: BossHudWorldQueries,
    mut root_q: Query<&mut Node, BossHudRootFilter>,
    mut fills_q: ParamSet<(BossHudShieldFillQ, BossHudHpFillQ)>,
    mut texts_q: ParamSet<(
        BossHudNameTextQ,
        BossHudPhaseTextQ,
        BossHudShieldTextQ,
        BossHudHpTextQ,
    )>,
) {
    let BossHudWorldQueries {
        time,
        paused,
        boss_q,
        pylon_q,
        player_q,
        sh_core_q,
        sh_pylon_q,
    } = world_q;
    if !paused.0 {
        *pulse_time += time.delta_secs();
    }
    let Ok(mut root_node) = root_q.single_mut() else {
        return;
    };

    let live_boss = boss_q
        .iter()
        .find(|(_, _, hp, _)| !is_destroyed(hp.current));

    let (
        display_name,
        name_color,
        hp_cur,
        hp_max,
        sh_cur,
        sh_max,
        invulnerable,
        overdrive,
        phase_key,
        live_pylons,
        total_pylons,
    ) = if let Some((boss_entity, boss, hp, sh)) = live_boss {
        let prof = boss_profile(boss.profile);
        let live_pylons = pylon_q
            .iter()
            .filter(|(p, php)| p.boss_entity == boss_entity && !is_destroyed(php.current))
            .count();
        let phase_key = match (boss.phase, boss.is_invulnerable()) {
            (BossPhase::Phase1Pressure, _) => 1,
            (BossPhase::Phase2ShieldLockdown, true) => 2,
            (BossPhase::Phase2ShieldLockdown, false) => 3,
            (BossPhase::Phase3Overdrive, _) => 4,
        };
        (
            prof.name,
            Color::srgb(
                (prof.primary_color_rgb[0] * 0.45).clamp(0.4, 1.0),
                (prof.primary_color_rgb[1] * 0.45).clamp(0.4, 1.0),
                (prof.primary_color_rgb[2] * 0.45).clamp(0.4, 1.0),
            ),
            hp.current,
            hp.max,
            sh.current,
            sh.max,
            boss.is_invulnerable(),
            boss.phase == BossPhase::Phase3Overdrive,
            phase_key,
            live_pylons,
            BOSS_PYLON_COUNT,
        )
    } else {
        let p_pos = player_q.single().ok().map(|p| p.0);
        let live_sh = sh_core_q.iter().find(|(core, pos, hp, sh)| {
            !is_destroyed(hp.current)
                && (core.aggro_triggered
                    || !core.barrier_active
                    || hp.current < hp.max
                    || sh.current < sh.max
                    || p_pos.is_some_and(|p| p.distance(pos.0) <= 1_650.0))
        });
        let Some((core, _, hp, sh)) = live_sh else {
            if cache.visible {
                root_node.display = Display::None;
                cache.visible = false;
            }
            return;
        };
        let Some(prof) = stronghold_profile(core.sector) else {
            return;
        };
        let live_pylons = sh_pylon_q
            .iter()
            .filter(|(p, php)| p.sector == core.sector && !is_destroyed(php.current))
            .count();
        let phase_key = if core.barrier_active { 10 } else { 11 };
        (
            prof.name,
            Color::srgb(
                (prof.primary_color_rgb[0] * 0.45).clamp(0.4, 1.0),
                (prof.primary_color_rgb[1] * 0.45).clamp(0.4, 1.0),
                (prof.primary_color_rgb[2] * 0.45).clamp(0.4, 1.0),
            ),
            hp.current,
            hp.max,
            sh.current,
            sh.max,
            core.is_invulnerable(),
            false,
            phase_key,
            live_pylons,
            core.initial_pylons as usize,
        )
    };

    if !cache.visible {
        root_node.display = Display::Flex;
        cache.visible = true;
    }

    let hp_ratio = if hp_max > 0.0 {
        (hp_cur / hp_max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sh_ratio = if sh_max > 0.0 {
        (sh_cur / sh_max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let hp_pct = (hp_ratio * 100.0).round() as u32;
    let sh_pct = (sh_ratio * 100.0).round() as u32;
    let hp_int = hp_cur.round().max(0.0) as u32;
    let hp_max_int = hp_max.round().max(0.0) as u32;
    let sh_int = sh_cur.round().max(0.0) as u32;
    let sh_max_int = sh_max.round().max(0.0) as u32;

    if let Ok((mut fill_node, mut fill_color)) = fills_q.p0().single_mut() {
        let next_width = Val::Percent(sh_pct as f32);
        if fill_node.width != next_width {
            fill_node.width = next_width;
        }
        if invulnerable {
            let pulse = 0.5 + 0.5 * (*pulse_time * 7.0).sin();
            fill_color.0 = Color::srgb(0.85 + 0.15 * pulse, 0.72 + 0.18 * pulse, 0.25);
        } else if cache.invulnerable || fill_color.0 != Color::srgb(0.20, 0.75, 1.0) {
            fill_color.0 = Color::srgb(0.20, 0.75, 1.0);
        }
    }

    if let Ok((mut fill_node, mut fill_color)) = fills_q.p1().single_mut() {
        let next_width = Val::Percent(hp_pct as f32);
        if fill_node.width != next_width {
            fill_node.width = next_width;
        }
        let next_color = if invulnerable {
            Color::srgb(0.65, 0.58, 0.28)
        } else if overdrive {
            Color::srgb(1.0, 0.22, 0.42)
        } else {
            Color::srgb(0.92, 0.22, 0.26)
        };
        if fill_color.0 != next_color {
            fill_color.0 = next_color;
        }
    }

    if cache.boss_name != display_name
        || cache.phase_key != phase_key
        || cache.live_pylons != live_pylons
    {
        if let Ok((mut name_t, mut name_c)) = texts_q.p0().single_mut() {
            set_text_if_changed(&mut name_t, display_name);
            name_c.0 = name_color;
        }
        if let Ok((mut phase_t, mut phase_c)) = texts_q.p1().single_mut() {
            let (label, color) = match phase_key {
                1 => ("PHASE 1".to_string(), Color::srgb(1.0, 0.68, 0.35)),
                2 => (
                    format!("PHASE 2 • DESTROY SHIELD PYLONS ({live_pylons}/{total_pylons})"),
                    Color::srgb(1.0, 0.90, 0.32),
                ),
                3 => (
                    "PHASE 2 • BARRIER SHATTERED".to_string(),
                    Color::srgb(0.45, 0.96, 1.0),
                ),
                10 => (
                    format!("STRONGHOLD • DESTROY SHIELD PYLONS ({live_pylons}/{total_pylons})"),
                    Color::srgb(1.0, 0.90, 0.32),
                ),
                11 => (
                    "STRONGHOLD • CORE VULNERABLE".to_string(),
                    Color::srgb(1.0, 0.50, 0.35),
                ),
                _ => (
                    "PHASE 3 • OVERDRIVE".to_string(),
                    Color::srgb(1.0, 0.32, 0.52),
                ),
            };
            set_text_if_changed(&mut phase_t, &label);
            phase_c.0 = color;
        }
        cache.boss_name = display_name;
        cache.phase_key = phase_key;
        cache.live_pylons = live_pylons;
    }

    if cache.shield_text_dirty(sh_int, sh_max_int, sh_pct, invulnerable) {
        if let Ok(mut t) = texts_q.p2().single_mut() {
            let label = if invulnerable {
                format!("SHIELD LOCKED • {sh_int} / {sh_max_int}")
            } else {
                format!("SHD {sh_int} / {sh_max_int}")
            };
            set_text_if_changed(&mut t, &label);
        }
        cache.sh_int = sh_int;
        cache.sh_max_int = sh_max_int;
        cache.sh_pct = sh_pct;
        cache.invulnerable = invulnerable;
    }
    cache.overdrive = overdrive;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boss_hud_cache_marks_shield_dirty_when_invulnerable_flips_at_zero_shield() {
        let cache = BossHudCache {
            visible: true,
            sh_int: 0,
            sh_max_int: 50_000,
            sh_pct: 0,
            invulnerable: false,
            ..Default::default()
        };
        assert!(!cache.shield_text_dirty(0, 50_000, 0, false));
        assert!(cache.shield_text_dirty(0, 50_000, 0, true));
    }
}
