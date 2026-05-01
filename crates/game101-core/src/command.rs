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
}
