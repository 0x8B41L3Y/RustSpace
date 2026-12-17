use bevy::prelude::*;
use domain::quests::{QuestId, QuestStateData};

/// Persistent teaching quest progress, pinned tracker, and seen contextual hints.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default, Reflect)]
#[reflect(Resource)]
pub struct QuestState {
    #[reflect(ignore)]
    pub data: QuestStateData,
}

/// Queue of newly completed [`QuestId`]s waiting for the client UI to show a toast.
///
/// Persists across `FixedUpdate` -> `Update` and pause states until `crates/app` drains it.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default, Reflect)]
#[reflect(Resource)]
pub struct PendingQuestToasts {
    #[reflect(ignore)]
    pub queue: Vec<QuestId>,
}
