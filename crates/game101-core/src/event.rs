use serde::{Deserialize, Serialize};

use crate::card::{Card, Suit};
use crate::player::PlayerId;
use crate::state::{Direction, GameId, RoundId};

/// One seat's hand captured at round end (before scoring folds cards away).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatHandSnapshot {
    pub player_id: PlayerId,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameEvent {
    RoundStarted {
        round_id: RoundId,
        dealer_id: PlayerId,
        opening: Card,
    },
    CardPlayed {
        player_id: PlayerId,
        card: Card,
        declared_suit: Option<Suit>,
    },
    CardsDrawn {
        player_id: PlayerId,
        cards: Vec<Card>,
    },
    DeckShuffled {
        new_deck: Vec<Card>,
    },
    TurnSkipped {
        player_id: PlayerId,
    },
    SuitDeclared {
        player_id: PlayerId,
        suit: Suit,
    },
    DirectionChanged {
        new_direction: Direction,
    },
    TurnChanged {
        next_player_id: PlayerId,
    },
    RoundFinished {
        winner_id: PlayerId,
        round_id: RoundId,
    },
    /// Snapshot of each active seat's hand immediately after [`RoundFinished`],
    /// before scoring and eliminations.
    RoundHandsSnapshot {
        seats: Vec<SeatHandSnapshot>,
    },
    ScoreApplied {
        player_id: PlayerId,
        delta: i32,
        total: i32,
    },
    PlayerEliminated {
        player_id: PlayerId,
    },
    /// Forced elimination mid-round; hand shuffled into discard. Always sets
    /// `current_player_id` to `resume_as_current` so state stays consistent.
    PlayerKickedAfk {
        player_id: PlayerId,
        returned_cards: Vec<Card>,
        resume_as_current: PlayerId,
    },
    GameFinished {
        winner_id: PlayerId,
        game_id: GameId,
    },
}
