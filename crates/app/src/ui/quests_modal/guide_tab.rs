//! `GUIDE` tab content: 5 scannable programmatic sections from `domain::guide`.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use domain::guide::guide_sections;

use super::super::UiScrollable;
use super::super::theme::CYAN_BORDER;
use super::super::widgets::{spawn_card, spawn_label};

pub(super) fn spawn_guide_tab(parent: &mut ChildSpawnerCommands) {
    let sections = guide_sections();
    let body_color = Color::srgb(0.78, 0.85, 0.94);

    parent
        .spawn((
            UiScrollable,
            ScrollPosition::default(),
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                row_gap: Val::Px(7.0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::right(Val::Px(4.0)),
                ..default()
            },
        ))
        .with_children(|list| {
            for section in sections {
                spawn_card(list, Val::Percent(100.0), 8.0, 4.0, CYAN_BORDER, |card| {
                    spawn_label(card, &section.title, 13.5, Color::srgb(0.45, 0.96, 1.0));
                    for line in &section.lines {
                        spawn_label(card, &format!("- {line}"), 11.5, body_color);
                    }
                });
            }
        });
}
