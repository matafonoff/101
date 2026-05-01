use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::card::Card;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlayerId(pub Uuid);

impl PlayerId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl Default for PlayerId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerKind {
    Human,
    Bot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerStatus {
    Active,
    Eliminated,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerState {
    pub id: PlayerId,
    pub display_name: String,
    pub kind: PlayerKind,
    pub status: PlayerStatus,
    pub hand: Vec<Card>,
    pub total_score: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_id_serde_round_trip() {
        let id = PlayerId::from_uuid(Uuid::nil());
        let json = serde_json::to_string(&id).expect("serialize PlayerId");
        let back: PlayerId = serde_json::from_str(&json).expect("deserialize PlayerId");
        assert_eq!(id, back);
    }

    #[test]
    fn player_state_serde_round_trip() {
        let state = PlayerState {
            id: PlayerId::from_uuid(Uuid::nil()),
            display_name: "Alice".to_string(),
            kind: PlayerKind::Human,
            status: PlayerStatus::Active,
            hand: Vec::new(),
            total_score: 0,
        };
        let json = serde_json::to_string(&state).expect("serialize PlayerState");
        let back: PlayerState = serde_json::from_str(&json).expect("deserialize PlayerState");
        assert_eq!(state, back);
    }
}
