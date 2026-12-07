//! Dark sci-fi Bevy 0.20.1 UI overlay: Main HUD, Controls Guide, Collapsible Dev Bar,
//! Bottom Action Bar, Live Minimap, Station Shop Modal, and Ship Hangar Modal.

mod dev_bar;
mod hangar;
mod hud;
mod minimap;
mod shop;

use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use domain::models::{AmmoPackKind, LaserAmmoType};
use sim::{
    AmmoStock, DevCommandMessage, PlayerInput, PlayerLoadout, PlayerProgression,
    PurchaseAmmoPackMessage, PurchaseItemMessage, PurchaseReactorMessage, SimPaused,
    ToggleEquipMessage, UpgradeItemMessage,
};

pub(super) const PANEL_BG: Color = Color::srgba(0.04, 0.06, 0.11, 0.88);
pub(super) const CARD_BG: Color = Color::srgba(0.07, 0.10, 0.17, 0.94);
pub(super) const MODAL_BG: Color = Color::srgba(0.02, 0.04, 0.08, 0.94);
pub(super) const CYAN_BORDER: Color = Color::srgba(0.15, 0.85, 1.0, 0.75);
pub(super) const DIM_BORDER: Color = Color::srgba(0.25, 0.35, 0.5, 0.55);
pub(super) const BTN_NORMAL: Color = Color::srgba(0.10, 0.16, 0.26, 0.95);
pub(super) const BTN_ACTIVE: Color = Color::srgba(0.12, 0.42, 0.55, 0.95);
pub(super) const BTN_DISABLED: Color = Color::srgba(0.12, 0.12, 0.16, 0.65);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveModal {
    #[default]
    None,
    Shop,
    Hangar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShopTab {
    #[default]
    All,
    Lasers,
    Shields,
    Engines,
    Reactors,
    Ammo,
}

#[derive(Resource, Default)]
pub struct UiState {
    pub active_modal: ActiveModal,
    pub shop_tab: ShopTab,
    pub show_controls: bool,
    pub show_dev_bar: bool,
    pub modal_dirty: bool,
}

#[derive(Component)]
pub(super) enum UiAction {
    ToggleControls,
    ToggleDevBar,
    OpenShop,
    OpenHangar,
    CloseModal,
    SelectShopTab(ShopTab),
    SelectAmmo(LaserAmmoType),
    BuyItem(String),
    BuyReactor(String),
    BuyAmmo(AmmoPackKind),
    ToggleEquip(String),
    UpgradeItem(String),
    Dev(DevCommandMessage),
}

#[derive(Component)]
pub(super) struct ModalRoot;

/// Returns `true` when any modal is open or the pointer is hovering/pressing a UI button.
#[must_use]
pub fn ui_blocks_world_input(
    ui_state: &UiState,
    hovered_q: &Query<(&Hovered, Has<Pressed>), With<UiButton>>,
) -> bool {
    if ui_state.active_modal != ActiveModal::None {
        return true;
    }
    hovered_q
        .iter()
        .any(|(hovered, pressed)| hovered.get() || pressed)
}

pub struct GameUiPlugin;

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiState>()
            .add_observer(handle_ui_button_clicks)
            .add_systems(Startup, hud::spawn_main_hud)
            .add_systems(
                Update,
                (
                    handle_ui_hotkeys,
                    sync_sim_pause,
                    hud::update_hud_text_and_bars,
                    minimap::update_minimap,
                    rebuild_modal_if_dirty,
                )
                    .chain()
                    .after(sim::systems::process_economy_and_loadout_system),
            );
    }
}

pub(super) fn spawn_small_button(parent: &mut ChildSpawnerCommands, label: &str, action: UiAction) {
    parent
        .spawn((
            UiButton,
            Hovered::default(),
            action,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(BTN_NORMAL),
            BorderColor::all(DIM_BORDER),
        ))
        .with_children(|btn| {
            btn.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.95, 0.95, 1.0)),
            ));
        });
}

fn handle_ui_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut controls_q: Query<&mut Node, (With<hud::ControlsPanel>, Without<dev_bar::DevBarPanel>)>,
    mut dev_q: Query<&mut Node, (With<dev_bar::DevBarPanel>, Without<hud::ControlsPanel>)>,
) {
    if keys.just_pressed(KeyCode::Escape) && ui_state.active_modal != ActiveModal::None {
        ui_state.active_modal = ActiveModal::None;
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::KeyB) {
        ui_state.active_modal = if ui_state.active_modal == ActiveModal::Shop {
            ActiveModal::None
        } else {
            ActiveModal::Shop
        };
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::KeyI) {
        ui_state.active_modal = if ui_state.active_modal == ActiveModal::Hangar {
            ActiveModal::None
        } else {
            ActiveModal::Hangar
        };
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::Backquote) {
        ui_state.show_dev_bar = !ui_state.show_dev_bar;
    }

    if let Ok(mut node) = controls_q.single_mut() {
        node.display = if ui_state.show_controls {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok(mut node) = dev_q.single_mut() {
        node.display = if ui_state.show_dev_bar {
            Display::Flex
        } else {
            Display::None
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_ui_button_clicks(
    mut click: On<PointerClick>,
    mut ui_state: ResMut<UiState>,
    mut player_input: ResMut<PlayerInput>,
    mut buy_item: MessageWriter<PurchaseItemMessage>,
    mut buy_reactor: MessageWriter<PurchaseReactorMessage>,
    mut buy_ammo: MessageWriter<PurchaseAmmoPackMessage>,
    mut toggle_equip: MessageWriter<ToggleEquipMessage>,
    mut upgrade_item: MessageWriter<UpgradeItemMessage>,
    mut dev_cmd: MessageWriter<DevCommandMessage>,
    action_q: Query<&UiAction>,
) {
    let Ok(action) = action_q.get(click.entity) else {
        return;
    };
    click.propagate(false);
    match action {
        UiAction::ToggleControls => {
            ui_state.show_controls = !ui_state.show_controls;
        }
        UiAction::ToggleDevBar => {
            ui_state.show_dev_bar = !ui_state.show_dev_bar;
        }
        UiAction::OpenShop => {
            ui_state.active_modal = ActiveModal::Shop;
            ui_state.modal_dirty = true;
        }
        UiAction::OpenHangar => {
            ui_state.active_modal = ActiveModal::Hangar;
            ui_state.modal_dirty = true;
        }
        UiAction::CloseModal => {
            ui_state.active_modal = ActiveModal::None;
            ui_state.modal_dirty = true;
        }
        UiAction::SelectShopTab(tab) => {
            ui_state.shop_tab = *tab;
            ui_state.modal_dirty = true;
        }
        UiAction::SelectAmmo(ammo) => {
            player_input.selected_ammo = *ammo;
        }
        UiAction::BuyItem(id) => {
            buy_item.write(PurchaseItemMessage {
                item_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::BuyReactor(id) => {
            buy_reactor.write(PurchaseReactorMessage {
                reactor_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::BuyAmmo(pack) => {
            buy_ammo.write(PurchaseAmmoPackMessage { pack: *pack });
            ui_state.modal_dirty = true;
        }
        UiAction::ToggleEquip(id) => {
            toggle_equip.write(ToggleEquipMessage {
                item_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::UpgradeItem(id) => {
            upgrade_item.write(UpgradeItemMessage {
                item_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::Dev(cmd) => {
            dev_cmd.write(*cmd);
            ui_state.modal_dirty = true;
        }
    }
}

fn sync_sim_pause(ui_state: Res<UiState>, mut paused: ResMut<SimPaused>) {
    let should_pause = ui_state.active_modal != ActiveModal::None;
    if paused.0 != should_pause {
        paused.0 = should_pause;
    }
}

#[allow(clippy::too_many_arguments)]
fn rebuild_modal_if_dirty(
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    existing_modal_q: Query<Entity, With<ModalRoot>>,
) {
    let should_rebuild = ui_state.modal_dirty
        || (ui_state.active_modal != ActiveModal::None
            && (progression.is_changed() || loadout.is_changed() || ammo.is_changed()));

    if !should_rebuild {
        return;
    }
    ui_state.modal_dirty = false;

    for entity in &existing_modal_q {
        commands.entity(entity).despawn();
    }

    match ui_state.active_modal {
        ActiveModal::None => {}
        ActiveModal::Shop => {
            shop::spawn_shop_modal(
                &mut commands,
                ui_state.shop_tab,
                &progression,
                &loadout,
                &ammo,
            );
        }
        ActiveModal::Hangar => {
            hangar::spawn_hangar_modal(&mut commands, &progression, &loadout);
        }
    }
}

pub(super) fn format_item_stat_line(stats: &domain::models::ItemStats) -> String {
    let mut parts = Vec::new();
    if let Some(dmg) = stats.damage {
        parts.push(format!("DMG +{dmg:.0}"));
    }
    if let Some(sh) = stats.shield {
        parts.push(format!("SHD +{sh:.0}"));
    }
    if let Some(spd) = stats.speed_bonus {
        parts.push(format!("SPD +{:.1}%", spd * 100.0));
    }
    if let Some(arch) = stats.weapon_archetype {
        parts.push(format!("{arch:?}"));
    }
    if let Some(sh_arch) = stats.shield_archetype {
        parts.push(format!("{sh_arch:?}"));
    }
    parts.push(format!("⚡ {:.0} MW", stats.power_draw));
    parts.join("  |  ")
}

pub(super) fn hex_to_ui_color(hex: u32) -> Color {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    Color::srgb(r, g, b)
}
