//! Main HUD overlay decomposed into focused submodules:
//! - `spawn`: top-level HUD layout builders
//! - `spawn_bars`: top-of-screen banners (mode pill, wave/raid alerts, Boss bar) & telemetry bar builder
//! - `telemetry`: animated HP/Shield/MW bars, cached telemetry text, action bar & jump gate prompt
//! - `bars`: control mode pill, fleet stance strip, Defense Gate & Outpost build bars
//! - `inspectors`: tactical Mining Hub & Outpost Factory inspector cards + raid alert banner

mod action_bar;
mod bars;
mod boss_bar;
mod build_bars;
mod inspectors;
mod quests_hud;
mod spawn;
mod spawn_bars;
mod spawn_panels;
mod telemetry;

use bevy::prelude::*;
use domain::defense::TurretKind;
use domain::industry::{ForgeRecipe, ShipyardRecipe, StructureKind};
use domain::models::LaserAmmoType;
use sim::FleetStance;

pub(super) use action_bar::update_hud_action_bar_system;
pub(super) use bars::{
    sync_hud_visibility_system, update_control_mode_pill_system, update_fleet_stance_bar_system,
};
pub(super) use boss_bar::update_boss_hud_bar_system;
pub(super) use build_bars::{update_defense_hud_system, update_outpost_hud_system};
pub(super) use inspectors::{
    update_factory_inspector_and_raid_banner_system, update_hub_inspector_system,
};
pub(super) use quests_hud::update_quest_hud_system;
pub(super) use spawn::spawn_main_hud;
pub(super) use telemetry::{update_hud_telemetry_bars_system, update_jump_gate_prompt_system};

#[derive(Resource)]
pub(crate) struct HudAnimationState {
    pub hp_ratio: f32,
    pub shield_ratio: f32,
    pub reactor_ratio: f32,
    pub last_selected_ammo: LaserAmmoType,
    pub dash_was_cooling: bool,
    pub rocket_was_cooling: bool,
    pub emp_was_cooling: bool,
    pub raid_banner_timer: f32,
}

impl Default for HudAnimationState {
    fn default() -> Self {
        Self {
            hp_ratio: 1.0,
            shield_ratio: 1.0,
            reactor_ratio: 0.0,
            last_selected_ammo: LaserAmmoType::Plasma,
            dash_was_cooling: false,
            rocket_was_cooling: false,
            emp_was_cooling: false,
            raid_banner_timer: 0.0,
        }
    }
}

/// Updates a `Text` component only when its string content actually changed, preventing
/// redundant Bevy cosmic-text re-shaping on idle frames.
#[inline]
pub(super) fn set_text_if_changed(text: &mut Text, next: &str) {
    if text.0 != next {
        text.0.clear();
        text.0.push_str(next);
    }
}

#[derive(Component)]
pub(super) struct HudSectorText;

#[derive(Component)]
pub(super) struct HudStatusText;

#[derive(Component)]
pub(super) struct HudEmitterText;

#[derive(Component)]
pub(super) struct HudModulatorText;

#[derive(Component)]
pub(super) struct JumpGatePromptPill;

#[derive(Component)]
pub(super) struct JumpGatePromptText;

#[derive(Component)]
pub(super) struct HudShipBarsGroup;

#[derive(Component)]
pub(super) struct HudHpBarFill;

#[derive(Component)]
pub(super) struct HudHpBarText;

#[derive(Component)]
pub(super) struct HudShieldBarFill;

#[derive(Component)]
pub(super) struct HudShieldBarText;

#[derive(Component)]
pub(super) struct HudReactorBarFill;

#[derive(Component)]
pub(super) struct HudReactorBarText;

#[derive(Component)]
pub(super) struct ControlsToggleButton;

#[derive(Component)]
pub(super) struct ControlsPanel;

#[derive(Component)]
pub(super) struct AmmoSlotButton(pub LaserAmmoType);

#[derive(Component)]
pub(super) struct AmmoSlotLabel(pub LaserAmmoType);

#[derive(Component)]
pub(super) struct DashCooldownTile;

#[derive(Component)]
pub(super) struct DashCooldownText;

#[derive(Component)]
pub(super) struct DashCooldownBar;

#[derive(Component)]
pub(super) struct RocketCooldownTile;

#[derive(Component)]
pub(super) struct RocketCooldownText;

#[derive(Component)]
pub(super) struct RocketCooldownBar;

#[derive(Component)]
pub(super) struct EmpCooldownTile;

#[derive(Component)]
pub(super) struct EmpCooldownText;

#[derive(Component)]
pub(super) struct EmpCooldownBar;

#[derive(Component)]
pub(super) struct ShopNavButton;

#[derive(Component)]
pub(super) struct ShopNavLabel;

#[derive(Component)]
pub(super) struct ControlModePillButton;

#[derive(Component)]
pub(super) struct ControlModePillText;

#[derive(Component)]
pub(super) struct FleetStanceStripRoot;

#[derive(Component)]
pub(super) struct FleetStanceButton(pub FleetStance);

#[derive(Component)]
pub(super) struct FleetSweepButton;

#[derive(Component)]
pub(super) struct HudSweepBadge;

#[derive(Component)]
pub(super) struct HudSweepBadgeText;

#[derive(Component)]
pub(super) struct FleetSelectedBadgeText;

#[derive(Component)]
pub(super) struct DefenseWaveBanner;

#[derive(Component)]
pub(super) struct DefenseWaveBannerText;

#[derive(Component)]
pub(super) struct DefenseBuildBar;

#[derive(Component)]
pub(super) struct DefenseTurretButton(pub TurretKind);

#[derive(Component)]
pub(super) struct StartWaveEarlyButton;

#[derive(Component)]
pub(super) struct OutpostBuildToggleWrap;

#[derive(Component)]
pub(super) struct OutpostBuildBar;

#[derive(Component)]
pub(super) struct OutpostStructureButton(pub StructureKind);

#[derive(Component)]
pub(super) struct HubInspectorCard;

#[derive(Component)]
pub(super) struct HubInspectorTitleText;

#[derive(Component)]
pub(super) struct HubInspectorStatsText;

#[derive(Component)]
pub(super) struct HubInspectorGarrisonText;

#[derive(Component)]
pub(super) struct HubInspectorAssignButton;

#[derive(Component)]
pub(super) struct HubInspectorRecallButton;

#[derive(Component)]
pub(super) struct HubInspectorUpgradeButton;

#[derive(Component)]
pub(super) struct HubInspectorUpgradeText;

#[derive(Component)]
pub(super) struct HubInspectorRepairButton;

#[derive(Component)]
pub(super) struct HubInspectorRepairText;

#[derive(Component)]
pub(super) struct FactoryInspectorCard;

#[derive(Component)]
pub(super) struct FactoryInspectorTitleText;

#[derive(Component)]
pub(super) struct FactoryInspectorStatsText;

#[derive(Component)]
pub(super) struct FactoryInspectorRepairButton;

#[derive(Component)]
pub(super) struct FactoryInspectorRepairText;

#[derive(Component)]
pub(super) struct FactoryForgeRecipeRow;

#[derive(Component)]
pub(super) struct FactoryShipyardRecipeRow;

#[derive(Component)]
pub(super) struct FactoryForgeRecipeBtn(pub ForgeRecipe);

#[derive(Component)]
pub(super) struct FactoryShipyardRecipeBtn(pub ShipyardRecipe);

#[derive(Component)]
pub(super) struct FactoryInspectorStatusPill;

#[derive(Component)]
pub(super) struct FactoryInspectorStatusPillText;

#[derive(Component)]
pub(super) struct FactoryShipyardControlsRow;

#[derive(Component)]
pub(super) struct FactoryPauseButton;

#[derive(Component)]
pub(super) struct FactoryPauseButtonText;

#[derive(Component)]
pub(super) struct FactoryOutputModeButton;

#[derive(Component)]
pub(super) struct FactoryOutputModeButtonText;

#[derive(Component)]
pub(super) struct RaidAlertBanner;

#[derive(Component)]
pub(super) struct QuestsNavButton;

#[derive(Component)]
pub(super) struct QuestsNavLabel;

#[derive(Component)]
pub(super) struct PinnedQuestCard;

#[derive(Component)]
pub(super) struct PinnedQuestBody;

#[derive(Component)]
pub(super) struct PinnedQuestCollapseText;

#[derive(Component)]
pub(super) struct PinnedQuestTitleText;

#[derive(Component)]
pub(super) struct PinnedQuestStatusText;
