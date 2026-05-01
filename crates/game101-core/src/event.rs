use serde::{Deserialize, Serialize};

use crate::card::{Card, Suit};
use crate::player::PlayerId;
use crate::state::{Direction, GameId, RoundId};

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
    ScoreApplied {
        player_id: PlayerId,
        delta: i32,
        total: i32,
    },
    PlayerEliminated {
        player_id: PlayerId,
    },
    GameFinished {
        winner_id: PlayerId,
        game_id: GameId,
    },
}
