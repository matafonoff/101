use thiserror::Error;

use crate::card::CardId;
use crate::player::PlayerId;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GameError {
    #[error("player not found: {0:?}")]
    PlayerNotFound(PlayerId),
    #[error("card not found: {0:?}")]
    CardNotFound(CardId),
    #[error("not player's turn")]
    NotPlayerTurn,
    #[error("invalid phase for this action")]
    InvalidPhase,
    #[error("invalid move")]
    InvalidMove,
    #[error("must cover own eight first")]
    MustCoverOwnEight,
    #[error("must choose suit after queen")]
    MustChooseSuit,
    #[error("cannot end turn now")]
    CannotEndTurn,
    #[error("already drew from the deck this turn")]
    AlreadyDrewThisTurn,
    #[error("deck empty invariant broken")]
    DeckEmptyInvariantBroken,
    #[error("not enough players")]
    NotEnoughPlayers,
    #[error("too many players")]
    TooManyPlayers,
    /// A core invariant about `GameState` was broken (card multiset, phase
    /// references, eliminated-player constraints, etc). The payload is a
    /// short stable token so tests and logs can match without depending on
    /// the human-readable wording.
    #[error("game state invariant violated: {0}")]
    InvariantViolation(&'static str),
}
