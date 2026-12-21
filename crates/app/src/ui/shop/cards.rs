//! Shared Shop section header and card builders with hover tooltips.

use bevy::prelude::*;
use sim::{AmmoStock, PlayerLoadout, PlayerProgression};

use super::super::theme::{CYAN_BORDER, DIM_BORDER, UiButtonStyle};
use super::super::tooltips::UiTooltip;
use super::super::widgets::{spawn_card_with_tooltip, spawn_label, spawn_styled_button_with};
use super::super::{FleetRosterEntry, ShopTab, UiAction};

/// Borrowed data snapshot rendered by [`super::spawn_shop_modal`].
pub(in super::super) struct ShopModalData<'a> {
    pub active_tab: ShopTab,
    pub progression: &'a PlayerProgression,
    pub loadout: &'a PlayerLoadout,
    pub ammo: &'a AmmoStock,
    pub fleet_roster: &'a [FleetRosterEntry],
    pub live_supply: (usize, usize),
    pub can_switch_modulator: bool,
}

pub(super) fn spawn_section_header(parent: &mut ChildSpawnerCommands, text: &str) {
    parent
        .spawn(Node {
            width: Val::Percent(100.0),
            padding: UiRect::top(Val::Px(4.0)),
            ..default()
        })
        .with_children(|row| {
            spawn_label(row, text, 11.5, Color::srgb(0.45, 0.96, 1.0));
        });
}

/// Action-button metadata and card border highlight config for wide shop cards.
pub(super) struct ShopCardAction<'a> {
    pub label: &'a str,
    pub style: UiButtonStyle,
    pub highlight_border: bool,
    pub action: UiAction,
}

pub(super) fn spawn_wide_shop_card(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    subtitle: &str,
    card_action: ShopCardAction<'_>,
    tooltip: Option<UiTooltip>,
) {
    let border = if card_action.highlight_border {
        CYAN_BORDER
    } else {
        DIM_BORDER
    };
    let resolved_tooltip = tooltip.unwrap_or_else(|| UiTooltip::new(title, subtitle));
    spawn_card_with_tooltip(
        parent,
        Val::Px(340.0),
        10.0,
        6.0,
        border,
        Some(resolved_tooltip),
        |card| {
            spawn_label(card, title, 12.5, Color::WHITE);
            spawn_label(card, subtitle, 11.0, Color::srgb(0.68, 0.86, 0.96));
            spawn_styled_button_with(
                card,
                card_action.label,
                card_action.style,
                11.0,
                UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                Some(Color::WHITE),
                card_action.action,
            );
        },
    );
}

pub(super) fn spawn_shop_card(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    stats: &str,
    btn_label: &str,
    btn_style: UiButtonStyle,
    action: UiAction,
    tooltip: Option<UiTooltip>,
) {
    let resolved_tooltip = tooltip.unwrap_or_else(|| UiTooltip::new(title, stats));
    spawn_card_with_tooltip(
        parent,
        Val::Px(215.0),
        8.0,
        5.0,
        DIM_BORDER,
        Some(resolved_tooltip),
        |card| {
            spawn_label(card, title, 12.0, Color::srgb(0.92, 0.97, 1.0));
            spawn_label(card, stats, 11.0, Color::srgb(0.65, 0.85, 0.95));
            spawn_styled_button_with(
                card,
                btn_label,
                btn_style,
                11.0,
                UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                None,
                action,
            );
        },
    );
}
