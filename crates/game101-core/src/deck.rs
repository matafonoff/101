use rand::Rng;
use rand::seq::SliceRandom;

use crate::card::{Card, CardId, Rank, Suit};
use crate::error::GameError;
use crate::player::PlayerId;
use crate::state::GameState;

/// All 36 distinct (suit, rank) cards with freshly minted `CardId`s.
///
/// Convention used across the crate: the **last** element of any `Vec<Card>`
/// representing a deck is the top of the deck (drawn via `pop`).
pub fn create_deck_36() -> Vec<Card> {
    let suits = [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades];
    let ranks = [
        Rank::Six,
        Rank::Seven,
        Rank::Eight,
        Rank::Nine,
        Rank::Ten,
        Rank::Jack,
        Rank::Queen,
        Rank::King,
        Rank::Ace,
    ];

    let mut deck = Vec::with_capacity(36);
    for suit in suits {
        for rank in ranks {
            deck.push(Card {
                id: CardId::new(),
                suit,
                rank,
            });
        }
    }
    deck
}

pub fn shuffle_deck<R: Rng + ?Sized>(deck: &mut [Card], rng: &mut R) {
    // shuffle multiple times to ensure good shuffle   
    for _ in 0..4 { 
        deck.shuffle(rng);
    }
    deck.shuffle(rng);
}

/// Recycle the discard pile back into the deck.
///
/// The current top discard stays on the table; the rest is shuffled and
/// pushed underneath whatever is currently in the deck. Returns
/// `DeckEmptyInvariantBroken` when there is nothing recyclable
/// (i.e. the discard pile holds at most the top card).
pub fn refill_deck_from_discard<R: Rng + ?Sized>(
    state: &mut GameState,
    rng: &mut R,
) -> Result<(), GameError> {
    if state.discard_pile.len() < 2 {
        return Err(GameError::DeckEmptyInvariantBroken);
    }

    let top = state
        .discard_pile
        .pop()
        .expect("discard_pile.len() >= 2, pop is safe");
    let mut moved: Vec<Card> = std::mem::take(&mut state.discard_pile);
    state.discard_pile.push(top);

    shuffle_deck(&mut moved, rng);
    let mut combined = moved;
    combined.extend(state.deck.drain(..));
    shuffle_deck(&mut combined, rng);
    state.deck = combined;
    Ok(())
}

/// Draw `count` cards into the given player's hand, refilling from the
/// discard pile as needed. Returns the cards drawn (in draw order) so
/// callers can emit `CardsDrawn` events.
pub(crate) fn draw_cards<R: Rng + ?Sized>(
    state: &mut GameState,
    player_id: PlayerId,
    count: usize,
    rng: &mut R,
) -> Result<Vec<Card>, GameError> {
    if state.player(player_id).is_none() {
        return Err(GameError::PlayerNotFound(player_id));
    }

    let mut drawn = Vec::with_capacity(count);
    for _ in 0..count {
        if state.deck.is_empty() {
            refill_deck_from_discard(state, rng)?;
        }
        let card = state.deck.pop().ok_or(GameError::DeckEmptyInvariantBroken)?;
        drawn.push(card);
    }

    let player = state
        .player_mut(player_id)
        .expect("player presence checked above");
    player.hand.extend(drawn.iter().cloned());
    Ok(drawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Suit;
    use crate::player::{PlayerKind, PlayerState, PlayerStatus};
    use crate::state::{Direction, GameId, RoundId, TurnPhase};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::HashSet;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(uuid::Uuid::from_bytes(bytes))
    }

    fn stub_player(id: PlayerId) -> PlayerState {
        PlayerState {
            id,
            display_name: "Stub".to_string(),
            kind: PlayerKind::Bot,
            status: PlayerStatus::Active,
            hand: Vec::new(),
            total_score: 0,
        }
    }

    fn empty_state(players: Vec<PlayerState>, discard_pile: Vec<Card>) -> GameState {
        let dealer = players.first().expect("at least one player").id;
        GameState {
            id: GameId::from_uuid(uuid::Uuid::nil()),
            round_id: RoundId::from_uuid(uuid::Uuid::nil()),
            players,
            dealer_id: dealer,
            current_player_id: dealer,
            direction: Direction::Clockwise,
            deck: Vec::new(),
            discard_pile,
            declared_suit: None,
            phase: TurnPhase::Normal,
            round_number: 1,
            drawn_cards_this_turn: 0,
        }
    }

    fn seeded_rng() -> StdRng {
        StdRng::seed_from_u64(0xDEAD_BEEF)
    }

    #[test]
    fn deck_has_36_cards() {
        assert_eq!(create_deck_36().len(), 36);
    }

    #[test]
    fn deck_has_unique_card_ids() {
        let deck = create_deck_36();
        let ids: HashSet<CardId> = deck.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 36);
    }

    #[test]
    fn deck_covers_all_suit_rank_combos() {
        let deck = create_deck_36();
        let suits = [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades];
        let ranks = [
            Rank::Six,
            Rank::Seven,
            Rank::Eight,
            Rank::Nine,
            Rank::Ten,
            Rank::Jack,
            Rank::Queen,
            Rank::King,
            Rank::Ace,
        ];
        for suit in suits {
            for rank in ranks {
                assert!(
                    deck.iter().any(|c| c.suit == suit && c.rank == rank),
                    "missing {:?} of {:?}",
                    rank,
                    suit
                );
            }
        }
    }

    #[test]
    fn shuffle_preserves_multiset() {
        let mut deck = create_deck_36();
        let original_ids: HashSet<CardId> = deck.iter().map(|c| c.id).collect();
        let mut rng = seeded_rng();
        shuffle_deck(&mut deck, &mut rng);

        assert_eq!(deck.len(), 36);
        let shuffled_ids: HashSet<CardId> = deck.iter().map(|c| c.id).collect();
        assert_eq!(shuffled_ids, original_ids);
    }

    #[test]
    fn refill_keeps_top_discard() {
        let bottom = Card {
            id: CardId::new(),
            suit: Suit::Clubs,
            rank: Rank::Six,
        };
        let middle = Card {
            id: CardId::new(),
            suit: Suit::Hearts,
            rank: Rank::Nine,
        };
        let top = Card {
            id: CardId::new(),
            suit: Suit::Spades,
            rank: Rank::King,
        };

        let mut state = empty_state(
            vec![stub_player(pid(1))],
            vec![bottom.clone(), middle.clone(), top.clone()],
        );

        let mut rng = seeded_rng();
        refill_deck_from_discard(&mut state, &mut rng).expect("refill ok");

        assert_eq!(state.discard_pile, vec![top.clone()]);
        assert_eq!(state.deck.len(), 2);
        let deck_ids: HashSet<CardId> = state.deck.iter().map(|c| c.id).collect();
        assert!(deck_ids.contains(&bottom.id));
        assert!(deck_ids.contains(&middle.id));
    }

    #[test]
    fn refill_with_only_top_discard_errors() {
        let only = Card {
            id: CardId::new(),
            suit: Suit::Spades,
            rank: Rank::King,
        };
        let mut state = empty_state(vec![stub_player(pid(1))], vec![only]);
        let mut rng = seeded_rng();
        let err = refill_deck_from_discard(&mut state, &mut rng).unwrap_err();
        assert_eq!(err, GameError::DeckEmptyInvariantBroken);
    }

    #[test]
    fn refill_with_empty_discard_errors() {
        let mut state = empty_state(vec![stub_player(pid(1))], Vec::new());
        let mut rng = seeded_rng();
        assert_eq!(
            refill_deck_from_discard(&mut state, &mut rng).unwrap_err(),
            GameError::DeckEmptyInvariantBroken,
        );
    }

    #[test]
    fn draw_cards_pops_from_top_into_hand() {
        let bottom = Card {
            id: CardId::new(),
            suit: Suit::Clubs,
            rank: Rank::Six,
        };
        let top = Card {
            id: CardId::new(),
            suit: Suit::Spades,
            rank: Rank::King,
        };

        let mut state = empty_state(vec![stub_player(pid(1))], Vec::new());
        state.deck = vec![bottom.clone(), top.clone()];

        let mut rng = seeded_rng();
        let drawn = draw_cards(&mut state, pid(1), 1, &mut rng).expect("draw ok");
        assert_eq!(drawn, vec![top.clone()]);
        assert_eq!(state.deck, vec![bottom]);
        assert_eq!(state.player(pid(1)).unwrap().hand, vec![top]);
    }

    #[test]
    fn draw_cards_unknown_player_errors() {
        let mut state = empty_state(vec![stub_player(pid(1))], Vec::new());
        state.deck = vec![Card {
            id: CardId::new(),
            suit: Suit::Spades,
            rank: Rank::Ace,
        }];
        let mut rng = seeded_rng();
        let err = draw_cards(&mut state, pid(99), 1, &mut rng).unwrap_err();
        assert_eq!(err, GameError::PlayerNotFound(pid(99)));
    }

    #[test]
    fn draw_cards_triggers_refill_when_empty() {
        let bottom = Card {
            id: CardId::new(),
            suit: Suit::Hearts,
            rank: Rank::Nine,
        };
        let top = Card {
            id: CardId::new(),
            suit: Suit::Spades,
            rank: Rank::Queen,
        };

        let mut state = empty_state(
            vec![stub_player(pid(1))],
            vec![bottom.clone(), top.clone()],
        );
        let mut rng = seeded_rng();

        let drawn = draw_cards(&mut state, pid(1), 1, &mut rng).expect("refill+draw ok");
        assert_eq!(drawn.len(), 1);
        assert_eq!(state.discard_pile, vec![top.clone()]);
        assert_eq!(drawn[0].id, bottom.id);
    }
}
