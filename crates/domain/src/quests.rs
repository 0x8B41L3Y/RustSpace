//! Pure Rust teaching quest catalog, contextual hint IDs, progress state,
//! centralized reward table, auto-sorting, and pagination.
//!
//! Zero `bevy` dependencies.

use serde::{Deserialize, Serialize};

use crate::models::LaserAmmoType;

/// Number of quests displayed per page in the Quest Log UI.
pub const QUESTS_PER_PAGE: usize = 5;

/// Total number of quests in the prototype teaching catalog.
pub const QUEST_COUNT: usize = 15;

/// UI / world milestones that can trigger contextual hints and quest progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiMilestoneKind {
    ShopOpened,
    HangarOpened,
    TacticalViewOpened,
    JumpGateApproachedOrUsed,
    DefenseGateEntered,
    EmpireDashboardOpened,
}

/// One-shot contextual hint identifiers matching key UI/world milestones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ContextualHintId {
    Shop,
    Hangar,
    TacticalView,
    JumpGate,
    DefenseGate,
    EmpireCommand,
}

impl ContextualHintId {
    /// All 6 contextual hints in canonical order.
    pub const ALL: [ContextualHintId; 6] = [
        ContextualHintId::Shop,
        ContextualHintId::Hangar,
        ContextualHintId::TacticalView,
        ContextualHintId::JumpGate,
        ContextualHintId::DefenseGate,
        ContextualHintId::EmpireCommand,
    ];
}

/// All 15 teaching quests in internal sort order `1..=15`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum QuestId {
    FlightCheck,
    OutfittingAndGrid,
    ElementalAmmo,
    EmpShockwave,
    LootAndSalvage,
    FirstWingman,
    FleetCommand,
    GalaxyDefenseGate,
    CombatModes,
    IntoAmberBelt,
    FirstMiningHub,
    IndustrialLoop,
    EmpireCommand,
    GateMastery,
    SectorLiberation,
}

impl QuestId {
    /// All 15 quests in internal sort order `1..=15`.
    pub const ALL: [QuestId; QUEST_COUNT] = [
        QuestId::FlightCheck,
        QuestId::OutfittingAndGrid,
        QuestId::ElementalAmmo,
        QuestId::EmpShockwave,
        QuestId::LootAndSalvage,
        QuestId::FirstWingman,
        QuestId::FleetCommand,
        QuestId::GalaxyDefenseGate,
        QuestId::CombatModes,
        QuestId::IntoAmberBelt,
        QuestId::FirstMiningHub,
        QuestId::IndustrialLoop,
        QuestId::EmpireCommand,
        QuestId::GateMastery,
        QuestId::SectorLiberation,
    ];

    /// Zero-based array index (`0..15`).
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            QuestId::FlightCheck => 0,
            QuestId::OutfittingAndGrid => 1,
            QuestId::ElementalAmmo => 2,
            QuestId::EmpShockwave => 3,
            QuestId::LootAndSalvage => 4,
            QuestId::FirstWingman => 5,
            QuestId::FleetCommand => 6,
            QuestId::GalaxyDefenseGate => 7,
            QuestId::CombatModes => 8,
            QuestId::IntoAmberBelt => 9,
            QuestId::FirstMiningHub => 10,
            QuestId::IndustrialLoop => 11,
            QuestId::EmpireCommand => 12,
            QuestId::GateMastery => 13,
            QuestId::SectorLiberation => 14,
        }
    }

    /// One-based internal sort order (`1..=15`).
    #[must_use]
    pub const fn sort_order(self) -> u8 {
        (self.index() as u8) + 1
    }
}

/// Flat resource reward granted when claiming a completed quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuestReward {
    pub credits: u32,
    pub scrap: u32,
    pub ore: u32,
    pub rockets: u32,
    pub ammo: Option<(LaserAmmoType, u32)>,
}

/// Static metadata for a single teaching quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestDefinition {
    pub id: QuestId,
    pub sort_order: u8,
    pub title: &'static str,
    pub step_count: u8,
    pub reward: QuestReward,
}

const fn def(
    id: QuestId,
    title: &'static str,
    step_count: u8,
    reward: QuestReward,
) -> QuestDefinition {
    QuestDefinition {
        id,
        sort_order: id.sort_order(),
        title,
        step_count,
        reward,
    }
}

const fn res(credits: u32, scrap: u32, ore: u32, rockets: u32) -> QuestReward {
    QuestReward {
        credits,
        scrap,
        ore,
        rockets,
        ammo: None,
    }
}

const fn res_ammo(
    credits: u32,
    scrap: u32,
    ore: u32,
    rockets: u32,
    ammo: (LaserAmmoType, u32),
) -> QuestReward {
    QuestReward {
        credits,
        scrap,
        ore,
        rockets,
        ammo: Some(ammo),
    }
}

/// Centralized editable reward and metadata table for all 15 quests.
#[must_use]
pub const fn quest_definition(id: QuestId) -> QuestDefinition {
    match id {
        QuestId::FlightCheck => def(id, "Flight Check", 3, res(500, 5, 0, 4)),
        QuestId::OutfittingAndGrid => def(id, "Outfitting & Grid", 2, res(750, 10, 0, 0)),
        QuestId::ElementalAmmo => def(
            id,
            "Elemental Ammo",
            1,
            res_ammo(800, 0, 0, 0, (LaserAmmoType::Cryo, 25)),
        ),
        QuestId::EmpShockwave => def(id, "EMP Shockwave", 1, res(900, 10, 0, 4)),
        QuestId::LootAndSalvage => def(id, "Loot & Salvage", 1, res(1_000, 15, 10, 0)),
        QuestId::FirstWingman => def(id, "First Wingman", 1, res(1_200, 15, 0, 0)),
        QuestId::FleetCommand => def(id, "Fleet Command", 2, res(1_500, 20, 0, 5)),
        QuestId::GalaxyDefenseGate => def(id, "Galaxy Defense Gate", 3, res(2_000, 25, 15, 6)),
        QuestId::CombatModes => def(
            id,
            "Combat Modes",
            2,
            res_ammo(2_000, 20, 0, 0, (LaserAmmoType::Acid, 20)),
        ),
        QuestId::IntoAmberBelt => def(id, "Into Amber Belt", 1, res(2_200, 25, 20, 0)),
        QuestId::FirstMiningHub => def(id, "First Mining Hub", 2, res(2_500, 30, 30, 0)),
        QuestId::IndustrialLoop => def(id, "Industrial Loop", 1, res(3_000, 35, 40, 8)),
        QuestId::EmpireCommand => def(
            id,
            "Empire Command",
            1,
            res_ammo(3_500, 40, 40, 0, (LaserAmmoType::Arc, 10)),
        ),
        QuestId::GateMastery => def(id, "Gate Mastery", 1, res(5_000, 60, 60, 10)),
        QuestId::SectorLiberation => def(id, "Sector Liberation", 1, res(5_000, 75, 75, 12)),
    }
}

/// Bitmask covering all valid sub-steps for `step_count`.
#[must_use]
const fn valid_step_mask(step_count: u8) -> u8 {
    if step_count == 0 {
        0
    } else if step_count >= 8 {
        u8::MAX
    } else {
        (1u8 << step_count) - 1
    }
}

/// Per-quest progress state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuestEntryState {
    #[serde(default)]
    pub sub_steps_mask: u8,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub claimed: bool,
}

/// Persistent state for all teaching quests, pinned tracker, and seen hints.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuestStateData {
    /// Per-quest progress entries indexed by [`QuestId::index`].
    ///
    /// Serde deserialization of a fixed-size array requires exactly [`QUEST_COUNT`]
    /// elements, so adding or removing a quest requires bumping
    /// `SAVE_FORMAT_VERSION`.
    #[serde(default)]
    pub entries: [QuestEntryState; QUEST_COUNT],
    #[serde(default)]
    pub pinned_quest: Option<QuestId>,
    #[serde(default)]
    pub seen_hints: Vec<ContextualHintId>,
}

/// Alias for quest progression state.
pub type QuestProgress = QuestStateData;

impl QuestStateData {
    /// Returns a reference to the entry state for `id`.
    #[must_use]
    pub const fn entry(&self, id: QuestId) -> &QuestEntryState {
        &self.entries[id.index()]
    }

    /// Marks sub-step `bit` (`0..step_count`) as complete for `id`.
    ///
    /// Returns `true` ONLY on the exact transition where `completed` flips `false -> true`.
    pub fn mark_sub_step(&mut self, id: QuestId, bit: u8) -> bool {
        let def = quest_definition(id);
        if bit >= def.step_count {
            return false;
        }
        let valid_mask = valid_step_mask(def.step_count);
        let entry = &mut self.entries[id.index()];
        entry.sub_steps_mask |= 1u8 << bit;
        if !entry.completed && (entry.sub_steps_mask & valid_mask) == valid_mask {
            entry.completed = true;
            return true;
        }
        false
    }

    /// Marks `id` as complete immediately (setting all valid sub-step bits).
    ///
    /// Returns `true` ONLY on the exact transition where `completed` flips `false -> true`.
    pub fn complete_quest(&mut self, id: QuestId) -> bool {
        let valid_mask = valid_step_mask(quest_definition(id).step_count);
        let entry = &mut self.entries[id.index()];
        entry.sub_steps_mask |= valid_mask;
        if !entry.completed {
            entry.completed = true;
            return true;
        }
        false
    }

    /// Claims the reward for `id` if it is `completed && !claimed`.
    ///
    /// If `pinned_quest == Some(id)`, auto-advances `pinned_quest` to the next
    /// Active (incomplete) quest in internal order `1..=15`, skipping Ready-to-Claim
    /// quests, or `None` if all quests are complete.
    pub fn claim_quest(&mut self, id: QuestId) -> Option<QuestReward> {
        let entry = &mut self.entries[id.index()];
        if !entry.completed || entry.claimed {
            return None;
        }
        entry.claimed = true;

        if self.pinned_quest == Some(id) {
            self.pinned_quest = self.next_active_quest_after(id);
        }

        Some(quest_definition(id).reward)
    }

    /// Claims every `completed && !claimed` quest across the entire roster,
    /// applying pinned auto-advance if the pinned quest was claimed.
    pub fn claim_all_ready(&mut self) -> Vec<(QuestId, QuestReward)> {
        let mut claimed = Vec::new();
        for id in QuestId::ALL {
            if let Some(reward) = self.claim_quest(id) {
                claimed.push((id, reward));
            }
        }
        claimed
    }

    /// Returns the number of quests that are `completed && !claimed`.
    #[must_use]
    pub fn ready_to_claim_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.completed && !entry.claimed)
            .count()
    }

    /// Returns all 15 quest IDs sorted in display order:
    /// 1. Ready to Claim (`completed && !claimed`) by `sort_order`
    /// 2. Active/Unclaimed (`!completed`) by `sort_order`
    /// 3. Claimed (`claimed`) by `sort_order`
    #[must_use]
    pub fn sorted_quest_ids(&self) -> Vec<QuestId> {
        let mut sorted = Vec::with_capacity(QUEST_COUNT);
        for id in QuestId::ALL {
            let entry = &self.entries[id.index()];
            if entry.completed && !entry.claimed {
                sorted.push(id);
            }
        }
        for id in QuestId::ALL {
            let entry = &self.entries[id.index()];
            if !entry.completed {
                sorted.push(id);
            }
        }
        for id in QuestId::ALL {
            let entry = &self.entries[id.index()];
            if entry.claimed {
                sorted.push(id);
            }
        }
        sorted
    }

    /// Returns `(ids, clamped_page, total_pages)` for `page_index` (`QUESTS_PER_PAGE = 5`).
    #[must_use]
    pub fn page_slice(&self, page_index: usize) -> (Vec<QuestId>, usize, usize) {
        let sorted = self.sorted_quest_ids();
        let total_pages = sorted.len().div_ceil(QUESTS_PER_PAGE).max(1);
        let clamped_page = page_index.min(total_pages - 1);
        let start = clamped_page * QUESTS_PER_PAGE;
        let end = (start + QUESTS_PER_PAGE).min(sorted.len());
        (sorted[start..end].to_vec(), clamped_page, total_pages)
    }

    /// Returns `true` if `hint` has already been recorded as seen.
    #[must_use]
    pub fn has_seen_hint(&self, hint: ContextualHintId) -> bool {
        self.seen_hints.contains(&hint)
    }

    /// Records `hint` as seen. Returns `true` if it was newly added.
    pub fn mark_hint_seen(&mut self, hint: ContextualHintId) -> bool {
        if self.seen_hints.contains(&hint) {
            return false;
        }
        self.seen_hints.push(hint);
        true
    }

    /// Deduplicates `seen_hints` while preserving first-seen order.
    pub fn sanitize_seen_hints(&mut self) {
        let mut deduped = Vec::with_capacity(self.seen_hints.len());
        for &hint in &self.seen_hints {
            if !deduped.contains(&hint) {
                deduped.push(hint);
            }
        }
        self.seen_hints = deduped;
    }

    /// Recomputes `completed` from `sub_steps_mask`, clears invalid bits,
    /// clamps `claimed` -> `completed`, and deduplicates `seen_hints`.
    pub fn validate_and_normalize(&mut self) {
        for id in QuestId::ALL {
            let valid_mask = valid_step_mask(quest_definition(id).step_count);
            let entry = &mut self.entries[id.index()];
            entry.sub_steps_mask &= valid_mask;
            if entry.completed {
                entry.sub_steps_mask = valid_mask;
            } else if entry.sub_steps_mask == valid_mask {
                entry.completed = true;
            }
            if !entry.completed {
                entry.claimed = false;
            }
        }
        self.sanitize_seen_hints();
    }

    /// Finds the next incomplete (`!completed`) quest after `after_id` in
    /// internal order `1..=15` (wrapping around), skipping Ready-to-Claim quests.
    fn next_active_quest_after(&self, after_id: QuestId) -> Option<QuestId> {
        let start = after_id.index() + 1;
        for offset in 0..QUEST_COUNT {
            let idx = (start + offset) % QUEST_COUNT;
            let candidate = QuestId::ALL[idx];
            if !self.entries[idx].completed {
                return Some(candidate);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sub_step_transition_returns_true_only_once_on_completion() {
        let mut state = QuestStateData::default();
        assert!(!state.mark_sub_step(QuestId::FlightCheck, 0));
        assert!(!state.mark_sub_step(QuestId::FlightCheck, 0));
        assert!(!state.mark_sub_step(QuestId::FlightCheck, 1));
        assert!(!state.entry(QuestId::FlightCheck).completed);

        // Out-of-bounds bit is ignored.
        assert!(!state.mark_sub_step(QuestId::FlightCheck, 3));

        // Final sub-step completes the quest and returns true once.
        assert!(state.mark_sub_step(QuestId::FlightCheck, 2));
        assert!(state.entry(QuestId::FlightCheck).completed);

        // Subsequent calls return false.
        assert!(!state.mark_sub_step(QuestId::FlightCheck, 2));
        assert!(!state.complete_quest(QuestId::FlightCheck));
    }

    #[test]
    fn claim_quest_double_claim_returns_none_and_claim_all_ready_spans_pages() {
        let mut state = QuestStateData::default();
        assert!(state.complete_quest(QuestId::FlightCheck)); // Page 1
        assert!(state.complete_quest(QuestId::GalaxyDefenseGate)); // Page 2
        assert!(state.complete_quest(QuestId::SectorLiberation)); // Page 3
        assert_eq!(state.ready_to_claim_count(), 3);

        let first_reward = state.claim_quest(QuestId::FlightCheck);
        assert_eq!(
            first_reward,
            Some(quest_definition(QuestId::FlightCheck).reward)
        );
        assert_eq!(state.claim_quest(QuestId::FlightCheck), None);
        assert_eq!(state.ready_to_claim_count(), 2);

        let remaining = state.claim_all_ready();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0].0, QuestId::GalaxyDefenseGate);
        assert_eq!(remaining[1].0, QuestId::SectorLiberation);
        assert_eq!(state.ready_to_claim_count(), 0);
        assert!(state.claim_all_ready().is_empty());
    }

    #[test]
    fn pin_auto_advance_skips_ready_to_claim_and_lands_on_next_active() {
        let mut state = QuestStateData {
            pinned_quest: Some(QuestId::FlightCheck),
            ..Default::default()
        };

        // Complete FlightCheck (1), OutfittingAndGrid (2), and ElementalAmmo (3).
        // Quest 4 (EmpShockwave) remains Active (!completed).
        state.complete_quest(QuestId::FlightCheck);
        state.complete_quest(QuestId::OutfittingAndGrid);
        state.complete_quest(QuestId::ElementalAmmo);

        assert!(state.claim_quest(QuestId::FlightCheck).is_some());
        assert_eq!(state.pinned_quest, Some(QuestId::EmpShockwave));

        // If all quests are completed, claiming the pinned quest clears pinned_quest.
        for id in QuestId::ALL {
            state.complete_quest(id);
        }
        assert!(state.claim_quest(QuestId::EmpShockwave).is_some());
        assert_eq!(state.pinned_quest, None);
    }

    #[test]
    fn sorted_quest_ids_and_page_slice_across_all_three_pages() {
        let mut state = QuestStateData::default();
        // Claim quest 1, ready-to-claim quests 6 and 12, rest active.
        state.complete_quest(QuestId::FlightCheck);
        let _ = state.claim_quest(QuestId::FlightCheck);
        state.complete_quest(QuestId::FirstWingman);
        state.complete_quest(QuestId::IndustrialLoop);

        let sorted = state.sorted_quest_ids();
        assert_eq!(sorted.len(), 15);
        // Bucket 1: Ready to Claim
        assert_eq!(
            &sorted[0..2],
            &[QuestId::FirstWingman, QuestId::IndustrialLoop]
        );
        // Bucket 2: Active (2..15 excluding 6 and 12)
        assert_eq!(sorted[2], QuestId::OutfittingAndGrid);
        assert_eq!(sorted[13], QuestId::SectorLiberation);
        // Bucket 3: Claimed
        assert_eq!(sorted[14], QuestId::FlightCheck);

        let (p0, c0, t0) = state.page_slice(0);
        let (p1, c1, t1) = state.page_slice(1);
        let (p2, c2, t2) = state.page_slice(2);
        let (p99, c99, t99) = state.page_slice(99);

        assert_eq!((c0, t0), (0, 3));
        assert_eq!((c1, t1), (1, 3));
        assert_eq!((c2, t2), (2, 3));
        assert_eq!((c99, t99), (2, 3));
        assert_eq!(p0, sorted[0..5]);
        assert_eq!(p1, sorted[5..10]);
        assert_eq!(p2, sorted[10..15]);
        assert_eq!(p99, p2);
    }

    #[test]
    fn validate_and_normalize_and_serde_roundtrip() {
        let mut state = QuestStateData::default();
        // Corrupt state: invalid mask bits, claimed without completed, duplicate hints.
        state.entries[QuestId::ElementalAmmo.index()] = QuestEntryState {
            sub_steps_mask: 0b1111_1111,
            completed: false,
            claimed: false,
        };
        state.entries[QuestId::EmpShockwave.index()] = QuestEntryState {
            sub_steps_mask: 0,
            completed: false,
            claimed: true,
        };
        state.seen_hints = vec![
            ContextualHintId::Shop,
            ContextualHintId::Hangar,
            ContextualHintId::Shop,
        ];
        state.validate_and_normalize();

        assert_eq!(
            state.entry(QuestId::ElementalAmmo),
            &QuestEntryState {
                sub_steps_mask: 0b1,
                completed: true,
                claimed: false,
            }
        );
        assert_eq!(
            state.entry(QuestId::EmpShockwave),
            &QuestEntryState {
                sub_steps_mask: 0,
                completed: false,
                claimed: false,
            }
        );
        assert_eq!(
            state.seen_hints,
            vec![ContextualHintId::Shop, ContextualHintId::Hangar]
        );

        let json = serde_json::to_string(&state).expect("serialize");
        let decoded: QuestStateData = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(decoded, state);
    }

    #[test]
    fn validate_and_normalize_promotes_full_valid_mask_and_preserves_claimed() {
        let id = QuestId::FlightCheck;
        let valid_mask = valid_step_mask(quest_definition(id).step_count);
        let mut state = QuestStateData::default();
        state.entries[id.index()] = QuestEntryState {
            sub_steps_mask: valid_mask,
            completed: false,
            claimed: true,
        };

        state.validate_and_normalize();

        assert_eq!(
            state.entry(id),
            &QuestEntryState {
                sub_steps_mask: valid_mask,
                completed: true,
                claimed: true,
            }
        );
    }
}
