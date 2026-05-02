use serde::{Deserialize, Serialize};

use crate::card::{CardId, Suit};
use crate::player::PlayerId;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameCommand {
    PlayCard {
        player_id: PlayerId,
        card_id: CardId,
        declared_suit: Option<Suit>,
    },
    DrawCard {
        player_id: PlayerId,
    },
    EndTurn {
        player_id: PlayerId,
    },
    /// Remove the current player for inactivity; cards go to the discard pile.
    /// Only emitted by the host/runtime — not a normal player action.
    KickPlayerAfk {
        player_id: PlayerId,
    },
    /// Forfeit a seat after transport loss (server/runtime only).
    /// If `player_id` is the current player, behaves like [`KickPlayerAfk`]; otherwise eliminates the seat.
    ForfeitDisconnectedSeat { player_id: PlayerId },
}
