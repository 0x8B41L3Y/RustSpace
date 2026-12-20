//! Quest & Guide modal UI action handlers.

use domain::quests::{QUEST_COUNT, QUESTS_PER_PAGE};
use sim::{ClaimAllQuestsMessage, ClaimQuestMessage, MarkHintSeenMessage, PinQuestMessage};

use super::super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN};
use super::super::{ActiveModal, UiAction};
use super::{ClickResult, UiActionMessages, UiActionResources};
use crate::audio::UiSoundEvent;

pub(super) fn handle_quests(
    action: &UiAction,
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
) -> ClickResult {
    let out = match action {
        UiAction::OpenQuests => {
            if res.ui_state.active_modal.is_mandatory_choice() {
                return None;
            }
            res.ui_state.active_modal = if res.ui_state.active_modal == ActiveModal::Quests {
                ActiveModal::None
            } else {
                ActiveModal::Quests
            };
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::TogglePinnedTracker => {
            res.ui_state.pinned_tracker_collapsed = !res.ui_state.pinned_tracker_collapsed;
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::DismissHint => {
            if let Some(id) = res.ui_state.active_hint.take() {
                res.ui_state.last_seen_suppress = Some(id);
                msgs.mark_hint_seen.write(MarkHintSeenMessage(id));
            }
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::SelectQuestsTab(tab) => {
            res.ui_state.quests_tab = *tab;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::QuestsPagePrev => {
            if res.ui_state.quests_page == 0 {
                return None;
            }
            res.ui_state.quests_page -= 1;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::QuestsPageNext => {
            let max_page = QUEST_COUNT.div_ceil(QUESTS_PER_PAGE).saturating_sub(1);
            if res.ui_state.quests_page >= max_page {
                return None;
            }
            res.ui_state.quests_page += 1;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ClaimQuest(id) => {
            msgs.claim_quest.write(ClaimQuestMessage(*id));
            res.ui_state.modal_dirty = true;
            (FLASH_GREEN, Some(UiSoundEvent::Success))
        }
        UiAction::ClaimAllQuests => {
            if res.quest_state.data.ready_to_claim_count() == 0 {
                return None;
            }
            msgs.claim_all_quests.write(ClaimAllQuestsMessage);
            res.ui_state.modal_dirty = true;
            (FLASH_GREEN, Some(UiSoundEvent::Success))
        }
        UiAction::PinQuest(id) => {
            msgs.pin_quest.write(PinQuestMessage(*id));
            res.ui_state.modal_dirty = true;
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        _ => return None,
    };
    Some(out)
}
