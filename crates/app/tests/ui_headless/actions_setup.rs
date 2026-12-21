//! Canonical `UiAction` variant fixture list and rich world seeding for Test Group B.

use app::audio::AudioCategory;
use app::ui::{EmpireTab, QuestsTab, SettingsTab, ShopTab, UiAction};
use bevy::prelude::*;
use domain::defense::TurretKind;
use domain::empire::{DefenseRating, OutpostSnapshot};
use domain::fleet::{EmpireReservePool, FleetAssignment, FleetUnitKind};
use domain::industry::{
    FactoryKind, ForgeRecipe, ShipyardOutputMode, ShipyardRecipe, StructureKind,
};
use domain::models::{
    AmmoPackKind, Faction, InventoryItem, LaserAmmoType, ShieldModulatorId, WeaponEmitterId,
};
use domain::progression::{ShipHullId, ShipUpgradeKind};
use domain::quests::QuestId;
use domain::sector::SectorId;
use domain::settings::{
    BackdropQuality, BloomPreset, FpsLimit, GraphicsPreset, LightPoolMode, MinimapSize,
    RibbonQuality, ShieldShaderMode, VfxDensity,
};
use sim::{
    AmmoStock, Combatant, DevCommandMessage, EmpireOverviewCache, EmpireReserveState, FleetOrder,
    FleetStance, FleetUnit, Health, LastHitTime, MiningHub, OutpostFactory, Player, PlayerLoadout,
    PlayerProgression, Position2D,
};

use super::harness::HeadlessClientHarness;

pub const TEST_HUB_ID: u64 = 701;
pub const TEST_FACTORY_ID: u64 = 702;
pub const TEST_WING_UNIT_ID: u64 = 801;
pub const TEST_GARRISON_UNIT_ID: u64 = 802;

/// Canonical instance array covering every `UiAction` variant once.
///
/// Array length is pinned to `UiAction::VARIANT_COUNT` at compile time, so adding a new
/// `UiAction` variant fails to compile until a fixture instance is added here.
pub fn all_ui_actions() -> [UiAction; UiAction::VARIANT_COUNT] {
    [
        UiAction::ToggleControlMode,
        UiAction::ToggleControls,
        UiAction::ToggleDevBar,
        UiAction::OpenShop,
        UiAction::OpenHangar,
        UiAction::OpenSettings,
        UiAction::OpenEmpire,
        UiAction::OpenQuests,
        UiAction::TogglePinnedTracker,
        UiAction::DismissHint,
        UiAction::SelectQuestsTab(QuestsTab::Guide),
        UiAction::QuestsPagePrev,
        UiAction::QuestsPageNext,
        UiAction::ClaimQuest(QuestId::FlightCheck),
        UiAction::ClaimAllQuests,
        UiAction::PinQuest(Some(QuestId::FlightCheck)),
        UiAction::SelectEmpireTab(EmpireTab::Operations),
        UiAction::SelectRedeploySource {
            sector: SectorId::AmberBelt,
            hub_id: TEST_HUB_ID,
        },
        UiAction::SelectRedeployDest {
            sector: SectorId::CrimsonRift,
            hub_id: 901,
        },
        UiAction::DispatchTroops {
            from_sector: SectorId::AmberBelt,
            from_hub_id: TEST_HUB_ID,
            to_sector: SectorId::CrimsonRift,
            to_hub_id: 901,
            vanguards: 2,
            aegis_drones: 0,
            frigates: 0,
        },
        UiAction::OpenEmpireForAlert {
            sector: SectorId::AmberBelt,
            hub_id: Some(TEST_HUB_ID),
            alert_id: 1,
        },
        UiAction::DismissAlert(1),
        UiAction::CloseModal,
        UiAction::SelectShopTab(ShopTab::Ships),
        UiAction::SelectAmmo(LaserAmmoType::Cryo),
        UiAction::CycleWeaponEmitter,
        UiAction::BuyWeaponEmitter(WeaponEmitterId::Flak),
        UiAction::SelectWeaponEmitter(WeaponEmitterId::Railgun),
        UiAction::BuyShieldModulator(ShieldModulatorId::Bulwark),
        UiAction::SelectShieldModulator(ShieldModulatorId::Reactive),
        UiAction::BuyItem("las_2".to_string()),
        UiAction::BuyReactor("reactor_1".to_string()),
        UiAction::BuyAmmo(AmmoPackKind::Cryo),
        UiAction::BuyShipHull(ShipHullId::Bastion),
        UiAction::SelectShipHull(ShipHullId::Valkyrie),
        UiAction::RecruitFleetUnit(FleetUnitKind::VanguardInterceptor),
        UiAction::DismissFleetUnit(TEST_WING_UNIT_ID),
        UiAction::SetFleetStance(FleetStance::Engage),
        UiAction::ArmTurretPlacement(TurretKind::FlakBattery),
        UiAction::ToggleOutpostBar,
        UiAction::ArmOutpostPlacement(StructureKind::MiningHub),
        UiAction::UpgradeSelectedHub,
        UiAction::RepairSelectedHub,
        UiAction::SellSelectedHub,
        UiAction::AssignSelectedToHub,
        UiAction::RecallHubGarrisonToWing,
        UiAction::DeployReserveToSelectedHub {
            vanguards: 1,
            aegis_drones: 0,
            frigates: 0,
            deploy_all: false,
        },
        UiAction::RecallSelectedHubToReserve,
        UiAction::SetSelectedForgeRecipe(ForgeRecipe::CryoX2),
        UiAction::SetSelectedShipyardRecipe(ShipyardRecipe::AegisSupportDrone),
        UiAction::ToggleSelectedFactoryPaused,
        UiAction::ToggleSelectedShipyardOutputMode,
        UiAction::ToggleGlobalShipyardPause,
        UiAction::DeployReserveToOutpost {
            sector: SectorId::AmberBelt,
            hub_id: TEST_HUB_ID,
            vanguards: 1,
            aegis_drones: 0,
            frigates: 0,
        },
        UiAction::RecallOutpostToReserve {
            sector: SectorId::AmberBelt,
            hub_id: TEST_HUB_ID,
        },
        UiAction::RepairOutpost {
            sector: SectorId::AmberBelt,
            hub_id: TEST_HUB_ID,
        },
        UiAction::LaunchSectorSweep {
            sector: SectorId::AmberBelt,
            desired_total: 2,
        },
        UiAction::ToggleSectorAutoReinforce {
            sector: SectorId::AmberBelt,
            auto_reinforce: false,
        },
        UiAction::CancelSectorSweep {
            sector: SectorId::AmberBelt,
            recall_to_reserve: true,
        },
        UiAction::LaunchReplaySiege(SectorId::AmberBelt),
        UiAction::AssignSelectedToSweep,
        UiAction::RepairSelectedFactory,
        UiAction::SellSelectedFactory,
        UiAction::StartDefenseWaveEarly,
        UiAction::ExtractDefenseGate,
        UiAction::ContinueDefenseEndless,
        UiAction::BuySystemUpgrade(ShipUpgradeKind::MunitionsBay),
        UiAction::BuyAutoRocketCpu,
        UiAction::ToggleAutoRocketCpu,
        UiAction::ToggleEquip("las_1".to_string()),
        UiAction::UpgradeItem("las_1".to_string()),
        UiAction::SetUiScale(1.2),
        UiAction::SetCameraZoom(1.25),
        UiAction::SetFpsLimit(FpsLimit::Cap60),
        UiAction::SetBloomPreset(BloomPreset::High),
        UiAction::ChooseFirstBootGraphicsPreset(GraphicsPreset::Quality),
        UiAction::ApplyGraphicsPreset(GraphicsPreset::Performance),
        UiAction::SetBackdropQuality(BackdropQuality::Simplified),
        UiAction::SetShieldShaderMode(ShieldShaderMode::CapitalsAndPlayer),
        UiAction::SetRibbonQuality(RibbonQuality::Off),
        UiAction::SetLightPoolMode(LightPoolMode::ImpactsOnly),
        UiAction::SetArticulatedParts(false),
        UiAction::SetVfxDensity(VfxDensity::Low),
        UiAction::SetScreenShake(false),
        UiAction::SetShowFpsOverlay(true),
        UiAction::SetShowDamageNumbers(false),
        UiAction::SetShowTooltips(false),
        UiAction::SetShowHints(false),
        UiAction::ResetHints,
        UiAction::SetMinimapSize(MinimapSize::Large),
        UiAction::ShrinkMinimap,
        UiAction::GrowMinimap,
        UiAction::SetShowShipBars(false),
        UiAction::SetShowFleetStrip(false),
        UiAction::SetShowModePill(false),
        UiAction::SetShowControlsButton(false),
        UiAction::SetAudioMasterEnabled(false),
        UiAction::SetAudioMasterVolume(0.5),
        UiAction::SetAudioCategory {
            category: AudioCategory::Weapons,
            enabled: false,
        },
        UiAction::ResetSettings,
        UiAction::SelectSettingsTab(SettingsTab::SaveData),
        UiAction::SaveNow,
        UiAction::ExportSave,
        UiAction::RefreshSaveList,
        UiAction::ImportSaveFile("autosave.json".to_string()),
        UiAction::ResetProgressClick,
        UiAction::Dev(DevCommandMessage::FullHeal),
    ]
}

/// Seeds resources, loadout, reserves, structures, and fleet units so every `UiAction`
/// exercises its live success/dispatch path through `handle_ui_button_clicks`.
pub fn seed_rich_action_world(h: &mut HeadlessClientHarness) {
    {
        let mut prog = h.app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 5_000_000;
        prog.scrap = 5_000;
        prog.ore = 5_000;
    }
    h.app.world_mut().resource_mut::<AmmoStock>().cryo = 0;
    {
        let mut loadout = h.app.world_mut().resource_mut::<PlayerLoadout>();
        if !loadout.owns_weapon_emitter(WeaponEmitterId::Railgun) {
            loadout
                .unlocked_weapon_emitters
                .push(WeaponEmitterId::Railgun);
        }
        if !loadout.owns_shield_modulator(ShieldModulatorId::Reactive) {
            loadout
                .unlocked_shield_modulators
                .push(ShieldModulatorId::Reactive);
        }
        if !loadout.owns_hull(ShipHullId::Valkyrie) {
            loadout.owned_hulls.push(ShipHullId::Valkyrie);
        }
        if !loadout.owns_item("las_1") {
            let item = domain::config::item_catalog()
                .into_iter()
                .find(|i| i.id == "las_1")
                .expect("las_1 exists in catalog");
            loadout.inventory.push(InventoryItem::from(item));
        }
        loadout.auto_rocket_cpu_unlocked = false;
        loadout.auto_rocket_cpu_enabled = false;
    }
    {
        let mut q = h
            .app
            .world_mut()
            .query_filtered::<&mut LastHitTime, With<Player>>();
        if let Ok(mut hit) = q.single_mut(h.app.world_mut()) {
            hit.0 = -100.0;
        }
    }
    h.app.world_mut().resource_mut::<EmpireReserveState>().pool = EmpireReservePool {
        vanguards: 6,
        aegis_drones: 2,
        frigates: 2,
    };

    h.app.world_mut().spawn((
        MiningHub {
            structure_id: TEST_HUB_ID,
            tier: 1,
            tether_radius: 420.0,
            bot_rebuild_timer: 0.0,
            ore_remainder: 0.0,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: 40.0,
            is_targetable: true,
        },
        Position2D(Vec2::new(1_200.0, 1_200.0)),
        Health {
            current: 5_000.0,
            max: 14_000.0,
        },
    ));
    h.app.world_mut().spawn((
        OutpostFactory {
            structure_id: TEST_FACTORY_ID,
            kind: FactoryKind::FleetShipyard,
            parent_hub_id: TEST_HUB_ID,
            forge_recipe: ForgeRecipe::default(),
            shipyard_recipe: ShipyardRecipe::default(),
            paused: false,
            output_mode: ShipyardOutputMode::Reserve,
            cycle_progress: 0.0,
        },
        Combatant {
            faction: Faction::Player,
            hit_radius: 36.0,
            is_targetable: true,
        },
        Position2D(Vec2::new(1_320.0, 1_200.0)),
        Health {
            current: 3_000.0,
            max: 10_000.0,
        },
    ));
    h.app.world_mut().spawn((
        FleetUnit {
            id: TEST_WING_UNIT_ID,
            kind: FleetUnitKind::VanguardInterceptor,
            heading: 0.0,
            order: FleetOrder::EscortFlagship,
            slot_index: 0,
            assignment: FleetAssignment::FlagshipWing,
            sweep_patrol_index: 0,
        },
        Health {
            current: 1_000.0,
            max: 1_000.0,
        },
    ));
    h.app.world_mut().spawn((
        FleetUnit {
            id: TEST_GARRISON_UNIT_ID,
            kind: FleetUnitKind::VanguardInterceptor,
            heading: 0.0,
            order: FleetOrder::HoldPosition(Vec2::ZERO),
            slot_index: 1,
            assignment: FleetAssignment::Garrison {
                sector: SectorId::FrontierBay,
                hub_id: TEST_HUB_ID,
            },
            sweep_patrol_index: 0,
        },
        Health {
            current: 1_000.0,
            max: 1_000.0,
        },
    ));

    h.app
        .world_mut()
        .resource_mut::<EmpireOverviewCache>()
        .outposts
        .push(OutpostSnapshot {
            sector: SectorId::AmberBelt,
            hub_id: TEST_HUB_ID,
            tier: 1,
            hp: 7_000.0,
            max_hp: 14_000.0,
            shield: 4_000.0,
            max_shield: 8_000.0,
            lowest_structure_hp_ratio: 0.5,
            turret_count: 1,
            factory_count: 1,
            vanguards: 2,
            aegis_drones: 0,
            frigates: 0,
            defense_rating: DefenseRating::Fortified,
            under_attack: false,
            active_raiders: 0,
            repair_credits: 500,
            repair_scrap: 5,
        });
}
