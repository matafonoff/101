use game101_core::{Card, GameCommand, Rank, Rules, Suit, TurnPhase};

use crate::error::BotError;
use crate::helpers::{choose_declared_suit, find_playable_cards};
use crate::memory::BotMemory;
use crate::strategy::BotStrategy;
use crate::view::BotPlayerView;

/// Stateless first-valid bot. No long-term planning, no memory use.
///
/// Decision tree:
/// 1. Reject if it isn't our turn.
/// 2. In `MustCoverOwnEight` (ours), play the first playable card; if none,
///    draw.
/// 3. In any other in-play phase, play the first playable card; if none,
///    end turn if we've already drawn this turn, otherwise draw.
///
/// Queen plays declare a suit via [`choose_declared_suit`] over the hand we
/// hold *after* the queen is removed (queens themselves are wildcards).
#[derive(Default, Debug, Clone, Copy)]
pub struct DummyBot;

impl BotStrategy for DummyBot {
    fn choose_command(
        &self,
        view: &BotPlayerView,
        _memory: &mut BotMemory,
        rules: &Rules,
        _rng: &mut dyn rand::RngCore,
    ) -> Result<GameCommand, BotError> {
        if view.current_player_id != view.player_id {
            return Err(BotError::NotBotTurn);
        }
        match view.phase {
            TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. } => {
                return Err(BotError::NotBotTurn);
            }
            _ => {}
        }

        let must_cover_self = matches!(
            view.phase,
            TurnPhase::MustCoverOwnEight { player_id, .. } if player_id == view.player_id
        );

        let playable = find_playable_cards(view, rules);
        if let Some(&first) = playable.first() {
            return Ok(play_command(view, first));
        }

        if must_cover_self {
            return Ok(GameCommand::DrawCard { player_id: view.player_id });
        }
        if view.drawn_cards_this_turn > 0 {
            Ok(GameCommand::EndTurn { player_id: view.player_id })
        } else {
            Ok(GameCommand::DrawCard { player_id: view.player_id })
        }
    }
}

/// Build a `PlayCard` command for the card at `idx` in `view.hand`,
/// adding the queen-declared suit when needed.
fn play_command(view: &BotPlayerView, idx: usize) -> GameCommand {
    let card = view.hand[idx];
    let declared_suit = if card.rank == Rank::Queen {
        Some(declared_suit_for_queen(&view.hand, idx))
    } else {
        None
    };
    GameCommand::PlayCard {
        player_id: view.player_id,
        card_id: card.id,
        declared_suit,
    }
}

fn declared_suit_for_queen(hand: &[Card], queen_idx: usize) -> Suit {
    let remaining: Vec<Card> = hand
        .iter()
        .enumerate()
        .filter_map(|(i, c)| if i == queen_idx { None } else { Some(*c) })
        .collect();
    choose_declared_suit(&remaining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{Card, CardId, Direction, PlayerId, PlayerStatus, Rank};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use uuid::Uuid;

    use crate::memory::MemoryPolicy;
    use crate::view::PublicPlayer;

    fn rng() -> StdRng {
        StdRng::seed_from_u64(0)
    }

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::new(), suit, rank }
    }

    fn pub_player(id: PlayerId, hand_size: usize) -> PublicPlayer {
        PublicPlayer { id, hand_size, status: PlayerStatus::Active, total_score: 0 }
    }

    fn view(
        my_id: PlayerId,
        current: PlayerId,
        hand: Vec<Card>,
        top: Card,
    ) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand,
            players: vec![pub_player(pid(1), 3), pub_player(pid(2), 3), pub_player(pid(3), 3)],
            direction: Direction::Clockwise,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: current,
            drawn_cards_this_turn: 0,
        }
    }

    fn fresh_memory() -> BotMemory {
        BotMemory::new(MemoryPolicy::dummy())
    }

    #[test]
    fn dummy_not_bot_turn_rejected() {
        let v = view(pid(1), pid(2), vec![card(Suit::Hearts, Rank::Six)], card(Suit::Hearts, Rank::Nine));
        let mut mem = fresh_memory();
        let err = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn dummy_finished_phase_rejected() {
        let mut v = view(pid(1), pid(1), vec![card(Suit::Hearts, Rank::Six)], card(Suit::Hearts, Rank::Nine));
        v.phase = TurnPhase::RoundFinished { winner_id: pid(2) };
        let mut mem = fresh_memory();
        let err = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn dummy_plays_first_valid_card() {
        let h_hearts = card(Suit::Hearts, Rank::Six);
        let h_clubs = card(Suit::Clubs, Rank::Nine);
        let v = view(pid(1), pid(1), vec![h_hearts, h_clubs], card(Suit::Hearts, Rank::Nine));
        let mut mem = fresh_memory();
        let cmd = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, declared_suit, .. } => {
                assert_eq!(card_id, h_hearts.id);
                assert_eq!(declared_suit, None);
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn dummy_queen_declares_most_common_suit_in_remaining_hand() {
        let queen = card(Suit::Hearts, Rank::Queen);
        let c1 = card(Suit::Clubs, Rank::Nine);
        let c2 = card(Suit::Clubs, Rank::Six);
        let c3 = card(Suit::Spades, Rank::Six);
        let v = view(
            pid(1),
            pid(1),
            vec![queen, c1, c2, c3],
            card(Suit::Diamonds, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let cmd = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, declared_suit, .. } => {
                assert_eq!(card_id, queen.id);
                assert_eq!(declared_suit, Some(Suit::Clubs));
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn dummy_draws_when_no_playable_and_not_drawn_yet() {
        let v = view(
            pid(1),
            pid(1),
            vec![card(Suit::Spades, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let cmd = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).expect("ok");
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid(1)));
    }

    #[test]
    fn dummy_ends_turn_when_no_playable_after_draw() {
        let mut v = view(
            pid(1),
            pid(1),
            vec![card(Suit::Spades, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        v.drawn_cards_this_turn = 1;
        let mut mem = fresh_memory();
        let cmd = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).expect("ok");
        assert!(matches!(cmd, GameCommand::EndTurn { player_id } if player_id == pid(1)));
    }

    #[test]
    fn dummy_must_cover_eight_plays_valid_card() {
        let cover = card(Suit::Hearts, Rank::Nine);
        let other = card(Suit::Spades, Rank::Six);
        let mut v = view(
            pid(1),
            pid(1),
            vec![cover, other],
            card(Suit::Hearts, Rank::Eight),
        );
        v.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: v.top_discard.id,
        };
        let mut mem = fresh_memory();
        let cmd = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).expect("ok");
        assert!(matches!(cmd, GameCommand::PlayCard { card_id, .. } if card_id == cover.id));
    }

    #[test]
    fn dummy_must_cover_eight_draws_when_no_playable() {
        let mut v = view(
            pid(1),
            pid(1),
            vec![card(Suit::Spades, Rank::Six)],
            card(Suit::Hearts, Rank::Eight),
        );
        v.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: v.top_discard.id,
        };
        v.drawn_cards_this_turn = 1;
        let mut mem = fresh_memory();
        let cmd = DummyBot.choose_command(&v, &mut mem, &Rules::default(), &mut rng()).expect("ok");
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid(1)));
    }
}
