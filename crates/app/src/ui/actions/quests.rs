//! Quest & Guide modal UI action handlers.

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
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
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
            res.ui_state.quests_page = res.ui_state.quests_page.saturating_sub(1);
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::QuestsPageNext => {
            res.ui_state.quests_page = (res.ui_state.quests_page + 1).min(2);
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ClaimQuest(id) => {
            msgs.claim_quest.write(ClaimQuestMessage(*id));
            res.ui_state.modal_dirty = true;
            (FLASH_GREEN, Some(UiSoundEvent::Success))
        }
        UiAction::ClaimAllQuests => {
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
