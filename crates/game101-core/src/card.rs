use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CardId(pub Uuid);

impl CardId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl Default for CardId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Suit {
    Clubs,
    Diamonds,
    Hearts,
    Spades,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rank {
    Six,
    Seven,
    Eight,
    Nine,
    Ten,
    Jack,
    Queen,
    King,
    Ace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Card {
    pub id: CardId,
    pub suit: Suit,
    pub rank: Rank,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_id_serde_round_trip() {
        let id = CardId::from_uuid(Uuid::nil());
        let json = serde_json::to_string(&id).expect("serialize CardId");
        let back: CardId = serde_json::from_str(&json).expect("deserialize CardId");
        assert_eq!(id, back);
    }

    #[test]
    fn card_id_new_is_unique() {
        let a = CardId::new();
        let b = CardId::new();
        assert_ne!(a, b);
    }

    #[test]
    fn card_serde_round_trip() {
        let card = Card {
            id: CardId::from_uuid(Uuid::nil()),
            suit: Suit::Spades,
            rank: Rank::King,
        };
        let json = serde_json::to_string(&card).expect("serialize Card");
        let back: Card = serde_json::from_str(&json).expect("deserialize Card");
        assert_eq!(card, back);
    }
}
