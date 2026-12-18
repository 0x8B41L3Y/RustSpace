//! Headless quest reward, command processing, and retroactive sync systems.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::defense::has_defense_gate_mastery;
use domain::industry::StructureKind;
use domain::models::{ShieldModulatorId, WeaponEmitterId};
use domain::quests::{QuestId, QuestReward, UiMilestoneKind};
use domain::sector::SectorId;

use crate::components::{FleetUnit, MiningHub, OutpostFactory};
use crate::messages::{
    ClaimAllQuestsMessage, ClaimQuestMessage, DefenseGateVictoryMessage, DefenseWaveClearedMessage,
    MarkHintSeenMessage, OffscreenOreDepositedMessage, OreDepositedMessage,
    OutpostStructurePlacedMessage, PinQuestMessage, ResetHintsMessage, SectorChangedMessage,
    SectorLiberatedMessage, UiMilestoneMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, ConquestState, DefenseWaveState, EmpireReserveState,
    PendingQuestToasts, PlayerLoadout, PlayerProgression, QuestState, SectorRegistry,
};

/// Awards all resources in `reward` into `progression` and `ammo`.
pub(crate) fn award_quest_reward(
    reward: &QuestReward,
    progression: &mut PlayerProgression,
    ammo: &mut AmmoStock,
) {
    progression.credits = progression.credits.saturating_add(reward.credits);
    progression.scrap = progression.scrap.saturating_add(reward.scrap);
    progression.ore = progression.ore.saturating_add(reward.ore);
    if reward.rockets > 0 {
        ammo.add_rockets(reward.rockets);
    }
    if let Some((ammo_type, amount)) = reward.ammo {
        ammo.add(ammo_type, amount);
    }
}

/// Enqueues `id` into `toasts` if not already pending.
pub(crate) fn notify_quest_completed(id: QuestId, toasts: &mut PendingQuestToasts) {
    if !toasts.queue.contains(&id) {
        toasts.queue.push(id);
    }
}

/// Marks `id` as complete and enqueues a toast if it transitioned `false -> true`.
pub(crate) fn complete_quest_and_notify(
    quest_state: &mut QuestState,
    toasts: &mut PendingQuestToasts,
    id: QuestId,
) {
    if quest_state.data.complete_quest(id) {
        notify_quest_completed(id, toasts);
    }
}

/// Marks `bit` of `id` as complete and enqueues a toast if `id` transitioned `false -> true`.
pub(crate) fn mark_sub_step_and_notify(
    quest_state: &mut QuestState,
    toasts: &mut PendingQuestToasts,
    id: QuestId,
    bit: u8,
) {
    if quest_state.data.mark_sub_step(id, bit) {
        notify_quest_completed(id, toasts);
    }
}

/// Grouped quest state and toast queue for clean system injection.
#[derive(SystemParam)]
pub struct QuestTracker<'w> {
    pub state: ResMut<'w, QuestState>,
    pub toasts: ResMut<'w, PendingQuestToasts>,
}

impl QuestTracker<'_> {
    pub fn complete(&mut self, id: QuestId) {
        complete_quest_and_notify(&mut self.state, &mut self.toasts, id);
    }

    pub fn mark_sub_step(&mut self, id: QuestId, bit: u8) {
        mark_sub_step_and_notify(&mut self.state, &mut self.toasts, id, bit);
    }
}

/// Grouped read-only state used by [`sync_retroactive_quests`].
#[derive(SystemParam)]
pub struct RetroactiveQuestContext<'w, 's> {
    pub active_sector: Res<'w, ActiveSector>,
    pub loadout: Res<'w, PlayerLoadout>,
    pub defense_state: Res<'w, DefenseWaveState>,
    pub conquest_state: Res<'w, ConquestState>,
    pub sector_registry: Res<'w, SectorRegistry>,
    pub reserve_state: Res<'w, EmpireReserveState>,
    pub fleet_q: Query<'w, 's, (), With<FleetUnit>>,
    pub hubs_q: Query<'w, 's, (), With<MiningHub>>,
    pub factories_q: Query<'w, 's, (), With<OutpostFactory>>,
}

/// Grouped quest command message readers for [`process_quest_commands_system`].
#[derive(SystemParam)]
pub struct QuestCommandMessages<'w, 's> {
    pub claim: MessageReader<'w, 's, ClaimQuestMessage>,
    pub claim_all: MessageReader<'w, 's, ClaimAllQuestsMessage>,
    pub pin: MessageReader<'w, 's, PinQuestMessage>,
    pub mark_hint: MessageReader<'w, 's, MarkHintSeenMessage>,
    pub reset_hints: MessageReader<'w, 's, ResetHintsMessage>,
    pub ui_milestone: MessageReader<'w, 's, UiMilestoneMessage>,
}

/// Read-only snapshot passed to [`sync_retroactive_quests`].
pub(crate) struct RetroactiveQuestSnapshot<'a> {
    pub active_sector: SectorId,
    pub loadout: &'a PlayerLoadout,
    pub defense_state: &'a DefenseWaveState,
    pub conquest_state: &'a ConquestState,
    pub sector_registry: &'a SectorRegistry,
    pub reserve_state: &'a EmpireReserveState,
    pub has_live_fleet: bool,
    pub has_live_hub: bool,
    pub has_live_factory: bool,
}

/// Grouped world event message readers for [`process_quest_commands_system`].
#[derive(SystemParam)]
pub struct QuestWorldEventMessages<'w, 's> {
    pub sector_changed: MessageReader<'w, 's, SectorChangedMessage>,
    pub structure_placed: MessageReader<'w, 's, OutpostStructurePlacedMessage>,
    pub ore_deposited: MessageReader<'w, 's, OreDepositedMessage>,
    pub offscreen_ore: MessageReader<'w, 's, OffscreenOreDepositedMessage>,
    pub wave_cleared: MessageReader<'w, 's, DefenseWaveClearedMessage>,
    pub gate_victory: MessageReader<'w, 's, DefenseGateVictoryMessage>,
    pub sector_liberated: MessageReader<'w, 's, SectorLiberatedMessage>,
}

/// Returns `true` if any retroactive quest condition is satisfied but not yet recorded.
fn retroactive_needs_sync(quest_state: &QuestState, snap: &RetroactiveQuestSnapshot<'_>) -> bool {
    let data = &quest_state.data;
    let step_missing = |id: QuestId, bit: u8| (data.entry(id).sub_steps_mask & (1u8 << bit)) == 0;

    if !snap.conquest_state.liberated_sectors.is_empty() {
        if !data.entry(QuestId::SectorLiberation).completed {
            return true;
        }
        if snap
            .conquest_state
            .liberated_sectors
            .contains(&SectorId::AmberBelt)
            && !data.entry(QuestId::IntoAmberBelt).completed
        {
            return true;
        }
    }
    if has_defense_gate_mastery(snap.defense_state.defense_gate_clears)
        && (!data.entry(QuestId::GalaxyDefenseGate).completed
            || !data.entry(QuestId::GateMastery).completed)
    {
        return true;
    }
    if snap.loadout.active_weapon_emitter != WeaponEmitterId::default()
        && step_missing(QuestId::CombatModes, 0)
    {
        return true;
    }
    if snap.loadout.active_shield_modulator != ShieldModulatorId::default()
        && step_missing(QuestId::CombatModes, 1)
    {
        return true;
    }
    if snap.active_sector == SectorId::AmberBelt && !data.entry(QuestId::IntoAmberBelt).completed {
        return true;
    }
    if snap.active_sector == SectorId::DefenseGate && step_missing(QuestId::GalaxyDefenseGate, 0) {
        return true;
    }
    if step_missing(QuestId::FirstMiningHub, 0)
        && (snap.has_live_hub
            || snap.sector_registry.sectors.values().any(|s| {
                s.structures
                    .iter()
                    .any(|st| matches!(st.kind, StructureKind::MiningHub))
            }))
    {
        return true;
    }
    if !data.entry(QuestId::IndustrialLoop).completed
        && (snap.has_live_factory
            || snap.sector_registry.sectors.values().any(|s| {
                s.structures
                    .iter()
                    .any(|st| matches!(st.kind, StructureKind::Factory(_)))
            }))
    {
        return true;
    }
    if !data.entry(QuestId::FirstWingman).completed
        && (snap.has_live_fleet || !snap.reserve_state.pool.is_empty())
    {
        return true;
    }
    false
}

/// Synchronizes quests that can be inferred from already-achieved persistent state.
pub(crate) fn sync_retroactive_quests(
    quest_state: &mut QuestState,
    toasts: Option<&mut PendingQuestToasts>,
    snap: RetroactiveQuestSnapshot<'_>,
) {
    let mut newly_completed: Vec<QuestId> = Vec::new();
    let mut check = |id: QuestId, completed_now: bool| {
        if completed_now {
            newly_completed.push(id);
        }
    };

    if !snap.conquest_state.liberated_sectors.is_empty() {
        check(
            QuestId::SectorLiberation,
            quest_state.data.complete_quest(QuestId::SectorLiberation),
        );
        if snap
            .conquest_state
            .liberated_sectors
            .contains(&SectorId::AmberBelt)
        {
            check(
                QuestId::IntoAmberBelt,
                quest_state.data.complete_quest(QuestId::IntoAmberBelt),
            );
        }
    }

    if has_defense_gate_mastery(snap.defense_state.defense_gate_clears) {
        check(
            QuestId::GalaxyDefenseGate,
            quest_state.data.complete_quest(QuestId::GalaxyDefenseGate),
        );
        check(
            QuestId::GateMastery,
            quest_state.data.complete_quest(QuestId::GateMastery),
        );
    }

    if snap.loadout.active_weapon_emitter != WeaponEmitterId::default() {
        check(
            QuestId::CombatModes,
            quest_state.data.mark_sub_step(QuestId::CombatModes, 0),
        );
    }
    if snap.loadout.active_shield_modulator != ShieldModulatorId::default() {
        check(
            QuestId::CombatModes,
            quest_state.data.mark_sub_step(QuestId::CombatModes, 1),
        );
    }

    if snap.active_sector == SectorId::AmberBelt {
        check(
            QuestId::IntoAmberBelt,
            quest_state.data.complete_quest(QuestId::IntoAmberBelt),
        );
    }
    if snap.active_sector == SectorId::DefenseGate {
        check(
            QuestId::GalaxyDefenseGate,
            quest_state
                .data
                .mark_sub_step(QuestId::GalaxyDefenseGate, 0),
        );
    }

    let any_hub = snap.has_live_hub
        || snap.sector_registry.sectors.values().any(|s| {
            s.structures
                .iter()
                .any(|st| matches!(st.kind, StructureKind::MiningHub))
        });
    if any_hub {
        check(
            QuestId::FirstMiningHub,
            quest_state.data.mark_sub_step(QuestId::FirstMiningHub, 0),
        );
    }

    let any_factory = snap.has_live_factory
        || snap.sector_registry.sectors.values().any(|s| {
            s.structures
                .iter()
                .any(|st| matches!(st.kind, StructureKind::Factory(_)))
        });
    if any_factory {
        check(
            QuestId::IndustrialLoop,
            quest_state.data.complete_quest(QuestId::IndustrialLoop),
        );
    }

    if snap.has_live_fleet || !snap.reserve_state.pool.is_empty() {
        check(
            QuestId::FirstWingman,
            quest_state.data.complete_quest(QuestId::FirstWingman),
        );
    }

    if let Some(toast_queue) = toasts {
        for id in newly_completed {
            notify_quest_completed(id, toast_queue);
        }
    }
}

/// Processes quest claim, pin, and hint commands in `SimUpdateSet` (runs even while paused).
pub fn process_quest_commands_system(
    mut quest_state: ResMut<QuestState>,
    mut toasts: ResMut<PendingQuestToasts>,
    mut progression: ResMut<PlayerProgression>,
    mut ammo: ResMut<AmmoStock>,
    mut msgs: QuestCommandMessages,
    mut world_events: QuestWorldEventMessages,
    ctx: RetroactiveQuestContext,
) {
    for msg in msgs.claim.read() {
        if let Some(reward) = quest_state.data.claim_quest(msg.0) {
            award_quest_reward(&reward, &mut progression, &mut ammo);
        }
    }

    let mut claim_all = false;
    for _ in msgs.claim_all.read() {
        claim_all = true;
    }
    if claim_all {
        for (_id, reward) in quest_state.data.claim_all_ready() {
            award_quest_reward(&reward, &mut progression, &mut ammo);
        }
    }

    if let Some(pin_msg) = msgs.pin.read().last() {
        quest_state.data.pinned_quest = pin_msg.0;
    }

    for hint_msg in msgs.mark_hint.read() {
        quest_state.data.mark_hint_seen(hint_msg.0);
    }

    let mut reset_hints = false;
    for _ in msgs.reset_hints.read() {
        reset_hints = true;
    }
    if reset_hints {
        quest_state.data.seen_hints.clear();
    }

    for milestone_msg in msgs.ui_milestone.read() {
        match milestone_msg.0 {
            UiMilestoneKind::HangarOpened => mark_sub_step_and_notify(
                &mut quest_state,
                &mut toasts,
                QuestId::OutfittingAndGrid,
                1,
            ),
            UiMilestoneKind::TacticalViewOpened => {
                mark_sub_step_and_notify(&mut quest_state, &mut toasts, QuestId::FleetCommand, 0);
            }
            UiMilestoneKind::DefenseGateEntered => mark_sub_step_and_notify(
                &mut quest_state,
                &mut toasts,
                QuestId::GalaxyDefenseGate,
                0,
            ),
            UiMilestoneKind::EmpireDashboardOpened => {
                complete_quest_and_notify(&mut quest_state, &mut toasts, QuestId::EmpireCommand);
            }
            UiMilestoneKind::ShopOpened | UiMilestoneKind::JumpGateApproachedOrUsed => {}
        }
    }

    for msg in world_events.sector_changed.read() {
        if msg.to == SectorId::DefenseGate {
            mark_sub_step_and_notify(&mut quest_state, &mut toasts, QuestId::GalaxyDefenseGate, 0);
        } else if msg.to == SectorId::AmberBelt {
            complete_quest_and_notify(&mut quest_state, &mut toasts, QuestId::IntoAmberBelt);
        }
    }

    for msg in world_events.structure_placed.read() {
        match msg.kind {
            StructureKind::MiningHub => {
                mark_sub_step_and_notify(&mut quest_state, &mut toasts, QuestId::FirstMiningHub, 0)
            }
            StructureKind::Factory(_) => {
                complete_quest_and_notify(&mut quest_state, &mut toasts, QuestId::IndustrialLoop);
            }
            StructureKind::Turret(_) => {
                if ctx.active_sector.current == SectorId::DefenseGate {
                    mark_sub_step_and_notify(
                        &mut quest_state,
                        &mut toasts,
                        QuestId::GalaxyDefenseGate,
                        1,
                    );
                }
            }
        }
    }

    for _ in world_events.ore_deposited.read() {
        mark_sub_step_and_notify(&mut quest_state, &mut toasts, QuestId::FirstMiningHub, 1);
    }

    for msg in world_events.offscreen_ore.read() {
        if msg.amount > 0 {
            mark_sub_step_and_notify(&mut quest_state, &mut toasts, QuestId::FirstMiningHub, 1);
        }
    }

    for msg in world_events.wave_cleared.read() {
        if msg.wave >= 1 {
            mark_sub_step_and_notify(&mut quest_state, &mut toasts, QuestId::GalaxyDefenseGate, 2);
        }
    }

    for _ in world_events.gate_victory.read() {
        complete_quest_and_notify(&mut quest_state, &mut toasts, QuestId::GalaxyDefenseGate);
        complete_quest_and_notify(&mut quest_state, &mut toasts, QuestId::GateMastery);
    }

    for msg in world_events.sector_liberated.read() {
        if matches!(msg.sector, SectorId::AmberBelt | SectorId::CrimsonRift) {
            complete_quest_and_notify(&mut quest_state, &mut toasts, QuestId::SectorLiberation);
        }
    }

    let snap = RetroactiveQuestSnapshot {
        active_sector: ctx.active_sector.current,
        loadout: &ctx.loadout,
        defense_state: &ctx.defense_state,
        conquest_state: &ctx.conquest_state,
        sector_registry: &ctx.sector_registry,
        reserve_state: &ctx.reserve_state,
        has_live_fleet: !ctx.fleet_q.is_empty(),
        has_live_hub: !ctx.hubs_q.is_empty(),
        has_live_factory: !ctx.factories_q.is_empty(),
    };
    if retroactive_needs_sync(&quest_state, &snap) {
        sync_retroactive_quests(&mut quest_state, Some(&mut toasts), snap);
    }
}
