use std::collections::HashMap;

use game101_core::{
    Card, Direction, GameEvent, GameState, PlayerId, PlayerKind, PlayerState, PlayerStatus, Rank,
    Suit, TurnPhase,
};

use super::dto::{
    bot_difficulty_to_string, CardDto, GameEventDto, LocalGameViewDto, PlayerRevealedHandDto,
    PlayerViewDto,
};
use super::profiles::{ProfileKind, UserProfile};

// ---------------------------------------------------------------------------
// Primitive encoders
// ---------------------------------------------------------------------------

pub fn suit_to_string(s: Suit) -> String {
    match s {
        Suit::Clubs => "clubs",
        Suit::Diamonds => "diamonds",
        Suit::Hearts => "hearts",
        Suit::Spades => "spades",
    }
    .to_string()
}

pub fn parse_suit(s: &str) -> Option<Suit> {
    match s.to_ascii_lowercase().as_str() {
        "clubs" => Some(Suit::Clubs),
        "diamonds" => Some(Suit::Diamonds),
        "hearts" => Some(Suit::Hearts),
        "spades" => Some(Suit::Spades),
        _ => None,
    }
}

pub fn rank_to_string(r: Rank) -> String {
    match r {
        Rank::Six => "six",
        Rank::Seven => "seven",
        Rank::Eight => "eight",
        Rank::Nine => "nine",
        Rank::Ten => "ten",
        Rank::Jack => "jack",
        Rank::Queen => "queen",
        Rank::King => "king",
        Rank::Ace => "ace",
    }
    .to_string()
}

pub fn direction_to_string(d: Direction) -> String {
    match d {
        Direction::Clockwise => "clockwise",
        Direction::CounterClockwise => "counterClockwise",
    }
    .to_string()
}

pub fn phase_to_string(p: &TurnPhase) -> String {
    match p {
        TurnPhase::Normal => "normal",
        TurnPhase::MustCoverOwnEight { .. } => "mustCoverOwnEight",
        TurnPhase::ChooseSuit { .. } => "chooseSuit",
        TurnPhase::RoundFinished { .. } => "roundFinished",
        TurnPhase::GameFinished { .. } => "gameFinished",
    }
    .to_string()
}

pub fn player_kind_to_string(k: PlayerKind) -> String {
    match k {
        PlayerKind::Human => "human",
        PlayerKind::Bot => "bot",
    }
    .to_string()
}

pub fn player_status_to_string(s: PlayerStatus) -> String {
    match s {
        PlayerStatus::Active => "active",
        PlayerStatus::Eliminated => "eliminated",
    }
    .to_string()
}

pub fn card_to_dto(c: &Card) -> CardDto {
    CardDto {
        id: c.id.0.to_string(),
        suit: suit_to_string(c.suit),
        rank: rank_to_string(c.rank),
    }
}

pub fn player_id_to_string(id: PlayerId) -> String {
    id.0.to_string()
}

// ---------------------------------------------------------------------------
// can_end_turn / can_draw
// ---------------------------------------------------------------------------

/// Whether the human at `your_id` may currently issue an `end_turn` command.
///
/// Mirrors the engine guards in `handle_end_turn`: must be the human's
/// turn, in an in-play phase, not in `MustCoverOwnEight`, and the human
/// must have drawn at least once this turn.
pub fn can_end_turn(state: &GameState, your_id: PlayerId) -> bool {
    if state.current_player_id != your_id {
        return false;
    }
    match state.phase {
        TurnPhase::Normal => state.drawn_cards_this_turn > 0,
        TurnPhase::MustCoverOwnEight { .. }
        | TurnPhase::ChooseSuit { .. }
        | TurnPhase::RoundFinished { .. }
        | TurnPhase::GameFinished { .. } => false,
    }
}

/// Whether the human at `your_id` may currently issue a `draw_card` command.
///
/// Drawing is legal in `Normal` phase only before the first draw this turn,
/// and in `MustCoverOwnEight` (when the bot would draw to try to cover).
pub fn can_draw(state: &GameState, your_id: PlayerId) -> bool {
    if state.current_player_id != your_id {
        return false;
    }
    match state.phase {
        TurnPhase::Normal => state.drawn_cards_this_turn == 0,
        TurnPhase::MustCoverOwnEight { .. } => true,
        TurnPhase::ChooseSuit { .. }
        | TurnPhase::RoundFinished { .. }
        | TurnPhase::GameFinished { .. } => false,
    }
}

// ---------------------------------------------------------------------------
// Event mapping
// ---------------------------------------------------------------------------

/// Convert a single engine event into its UI-safe representation.
///
/// `your_id` is the human player. For `CardsDrawn`, only the human's draws
/// keep the `cards` payload; bot draws are reported as a count. For
/// `DeckShuffled`, the new deck order is dropped entirely.
pub fn to_event_dto(event: &GameEvent, your_id: PlayerId) -> GameEventDto {
    match event {
        GameEvent::RoundStarted { round_id, dealer_id, opening } => GameEventDto::RoundStarted {
            round_id: round_id.0.to_string(),
            dealer_id: player_id_to_string(*dealer_id),
            opening: card_to_dto(opening),
        },
        GameEvent::CardPlayed { player_id, card, declared_suit } => GameEventDto::CardPlayed {
            player_id: player_id_to_string(*player_id),
            card: card_to_dto(card),
            declared_suit: declared_suit.map(suit_to_string),
        },
        GameEvent::CardsDrawn { player_id, cards } => {
            let count = cards.len() as u32;
            let cards_dto = if *player_id == your_id {
                Some(cards.iter().map(card_to_dto).collect())
            } else {
                None
            };
            GameEventDto::CardsDrawn {
                player_id: player_id_to_string(*player_id),
                cards: cards_dto,
                count,
            }
        }
        GameEvent::DeckShuffled { .. } => GameEventDto::DeckShuffled,
        GameEvent::TurnSkipped { player_id } => GameEventDto::TurnSkipped {
            player_id: player_id_to_string(*player_id),
        },
        GameEvent::SuitDeclared { player_id, suit } => GameEventDto::SuitDeclared {
            player_id: player_id_to_string(*player_id),
            suit: suit_to_string(*suit),
        },
        GameEvent::DirectionChanged { new_direction } => GameEventDto::DirectionChanged {
            new_direction: direction_to_string(*new_direction),
        },
        GameEvent::TurnChanged { next_player_id } => GameEventDto::TurnChanged {
            next_player_id: player_id_to_string(*next_player_id),
        },
        GameEvent::RoundFinished { winner_id, round_id } => GameEventDto::RoundFinished {
            winner_id: player_id_to_string(*winner_id),
            round_id: round_id.0.to_string(),
        },
        GameEvent::RoundHandsSnapshot { seats } => GameEventDto::RoundHandsSnapshot {
            seats: seats
                .iter()
                .map(|s| PlayerRevealedHandDto {
                    player_id: player_id_to_string(s.player_id),
                    cards: s.cards.iter().map(card_to_dto).collect(),
                })
                .collect(),
        },
        GameEvent::ScoreApplied { player_id, delta, total } => GameEventDto::ScoreApplied {
            player_id: player_id_to_string(*player_id),
            delta: *delta,
            total: *total,
        },
        GameEvent::PlayerEliminated { player_id } => GameEventDto::PlayerEliminated {
            player_id: player_id_to_string(*player_id),
        },
        GameEvent::GameFinished { winner_id, .. } => GameEventDto::GameFinished {
            winner_id: player_id_to_string(*winner_id),
        },
        GameEvent::PlayerKickedAfk { player_id, .. } => GameEventDto::PlayerKickedAfk {
            player_id: player_id_to_string(*player_id),
        },
    }
}

// ---------------------------------------------------------------------------
// State -> DTO
// ---------------------------------------------------------------------------

fn player_to_dto(
    player: &PlayerState,
    profile_map: &HashMap<PlayerId, UserProfile>,
    ready_for_next_round: bool,
) -> PlayerViewDto {
    let profile = profile_map.get(&player.id);
    let bot_difficulty = profile.and_then(|p| match &p.kind {
        ProfileKind::Bot { difficulty } => Some(bot_difficulty_to_string(*difficulty)),
        ProfileKind::Human => None,
    });
    let avatar_url = profile.and_then(|p| p.avatar_url.clone());

    PlayerViewDto {
        id: player_id_to_string(player.id),
        display_name: player.display_name.clone(),
        kind: player_kind_to_string(player.kind),
        status: player_status_to_string(player.status),
        hand_size: player.hand.len(),
        total_score: player.total_score,
        bot_difficulty,
        avatar_url,
        ready_for_next_round,
    }
}

fn round_winner_id(state: &GameState) -> Option<PlayerId> {
    match state.phase {
        TurnPhase::RoundFinished { winner_id } => Some(winner_id),
        _ => None,
    }
}

fn game_winner_id(state: &GameState) -> Option<PlayerId> {
    match state.phase {
        TurnPhase::GameFinished { winner_id } => Some(winner_id),
        _ => None,
    }
}

/// Build the snapshot returned to the UI after every command.
///
/// Caller guarantees `state.discard_pile` is non-empty (the engine maintains
/// this invariant from the opening card forward).
pub fn to_view_dto(
    state: &GameState,
    your_id: PlayerId,
    last_events: &[GameEvent],
    profile_map: &HashMap<PlayerId, UserProfile>,
    round_ready: Option<&HashMap<PlayerId, bool>>,
) -> LocalGameViewDto {
    let top_discard = state
        .top_discard()
        .copied()
        .expect("discard pile is non-empty after dealing");

    let discard_stack: Vec<CardDto> = state.discard_pile.iter().map(card_to_dto).collect();

    let revealed_hands_at_round_end = if matches!(state.phase, TurnPhase::RoundFinished { .. }) {
        last_events.iter().find_map(|e| match e {
            GameEvent::RoundHandsSnapshot { seats } => Some(
                seats
                    .iter()
                    .map(|s| PlayerRevealedHandDto {
                        player_id: player_id_to_string(s.player_id),
                        cards: s.cards.iter().map(card_to_dto).collect(),
                    })
                    .collect(),
            ),
            _ => None,
        })
    } else {
        None
    };

    let your_hand = state
        .player(your_id)
        .map(|p| p.hand.iter().map(card_to_dto).collect())
        .unwrap_or_default();

    let players = state
        .players
        .iter()
        .map(|p| {
            let ready = match (matches!(state.phase, TurnPhase::RoundFinished { .. }), round_ready)
            {
                (true, Some(m)) => {
                    if p.status != PlayerStatus::Active {
                        true
                    } else {
                        m.get(&p.id).copied().unwrap_or(false)
                    }
                }
                _ => false,
            };
            player_to_dto(p, profile_map, ready)
        })
        .collect();

    let last_events_dto = last_events
        .iter()
        .map(|e| to_event_dto(e, your_id))
        .collect();

    LocalGameViewDto {
        players,
        current_player_id: player_id_to_string(state.current_player_id),
        your_player_id: player_id_to_string(your_id),
        top_discard: card_to_dto(&top_discard),
        declared_suit: state.declared_suit.map(suit_to_string),
        phase: phase_to_string(&state.phase),
        your_hand,
        can_end_turn: can_end_turn(state, your_id),
        can_draw: can_draw(state, your_id),
        round_number: state.round_number,
        last_events: last_events_dto,
        round_winner_id: round_winner_id(state).map(player_id_to_string),
        game_winner_id: game_winner_id(state).map(player_id_to_string),
        discard_stack,
        revealed_hands_at_round_end,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_bots::BotDifficulty;
    use game101_core::{
        CardId, GameId, RoundId, NewGameOptions, NewPlayer, Rules, start_new_game,
    };
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use uuid::Uuid;

    use crate::game::profiles::ProfileKind;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::new(), suit, rank }
    }

    fn human_profile(id: PlayerId) -> UserProfile {
        UserProfile {
            user_id: id,
            display_name: "Alice".to_string(),
            avatar_url: None,
            kind: ProfileKind::Human,
        }
    }

    fn bot_profile(id: PlayerId, diff: BotDifficulty) -> UserProfile {
        UserProfile {
            user_id: id,
            display_name: "Bot".to_string(),
            avatar_url: None,
            kind: ProfileKind::Bot { difficulty: diff },
        }
    }

    fn three_player_game() -> GameState {
        let opts = NewGameOptions {
            rules: Rules::default(),
            players: vec![
                NewPlayer { id: pid(1), display_name: "Alice".into(), kind: PlayerKind::Human },
                NewPlayer { id: pid(2), display_name: "Bot 2".into(), kind: PlayerKind::Bot },
                NewPlayer { id: pid(3), display_name: "Bot 3".into(), kind: PlayerKind::Bot },
            ],
            dealer_id: Some(pid(1)),
        };
        let mut rng = StdRng::seed_from_u64(0xCAFEBABE);
        let (state, _) = start_new_game(opts, &mut rng).expect("start ok");
        state
    }

    #[test]
    fn phase_to_string_covers_all_variants() {
        assert_eq!(phase_to_string(&TurnPhase::Normal), "normal");
        assert_eq!(
            phase_to_string(&TurnPhase::MustCoverOwnEight { player_id: pid(1), eight_card_id: CardId::new() }),
            "mustCoverOwnEight"
        );
        assert_eq!(
            phase_to_string(&TurnPhase::RoundFinished { winner_id: pid(1) }),
            "roundFinished"
        );
        assert_eq!(
            phase_to_string(&TurnPhase::GameFinished { winner_id: pid(1) }),
            "gameFinished"
        );
        assert_eq!(
            phase_to_string(&TurnPhase::ChooseSuit { player_id: pid(1), queen_card_id: CardId::new() }),
            "chooseSuit"
        );
    }

    #[test]
    fn suit_round_trip() {
        for s in [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades] {
            let encoded = suit_to_string(s);
            assert_eq!(parse_suit(&encoded), Some(s));
        }
    }

    #[test]
    fn cards_drawn_for_human_includes_cards() {
        let your_id = pid(1);
        let drawn = vec![card(Suit::Hearts, Rank::Six), card(Suit::Clubs, Rank::Seven)];
        let evt = GameEvent::CardsDrawn { player_id: your_id, cards: drawn.clone() };
        let dto = to_event_dto(&evt, your_id);
        match dto {
            GameEventDto::CardsDrawn { cards, count, .. } => {
                assert_eq!(count, 2);
                let cards = cards.expect("human draw should include cards");
                assert_eq!(cards.len(), 2);
                assert_eq!(cards[0].id, drawn[0].id.0.to_string());
            }
            other => panic!("expected CardsDrawn, got {:?}", other),
        }
    }

    #[test]
    fn cards_drawn_for_bot_hides_cards_count_only() {
        let your_id = pid(1);
        let drawn = vec![card(Suit::Hearts, Rank::Six), card(Suit::Clubs, Rank::Seven)];
        let evt = GameEvent::CardsDrawn { player_id: pid(2), cards: drawn };
        let dto = to_event_dto(&evt, your_id);
        match dto {
            GameEventDto::CardsDrawn { cards, count, .. } => {
                assert!(cards.is_none());
                assert_eq!(count, 2);
            }
            other => panic!("expected CardsDrawn, got {:?}", other),
        }
    }

    #[test]
    fn deck_shuffled_hides_deck() {
        let evt = GameEvent::DeckShuffled { new_deck: vec![card(Suit::Hearts, Rank::Nine)] };
        let dto = to_event_dto(&evt, pid(1));
        assert!(matches!(dto, GameEventDto::DeckShuffled));
    }

    #[test]
    fn round_started_carries_round_id_dealer_opening() {
        let opening = card(Suit::Hearts, Rank::Nine);
        let round_id = RoundId::from_uuid(Uuid::nil());
        let evt = GameEvent::RoundStarted { round_id, dealer_id: pid(1), opening };
        let dto = to_event_dto(&evt, pid(1));
        match dto {
            GameEventDto::RoundStarted { round_id, dealer_id, opening } => {
                assert_eq!(round_id, "00000000-0000-0000-0000-000000000000");
                assert_eq!(dealer_id, pid(1).0.to_string());
                assert_eq!(opening.suit, "hearts");
                assert_eq!(opening.rank, "nine");
            }
            other => panic!("expected RoundStarted, got {:?}", other),
        }
    }

    #[test]
    fn game_finished_drops_game_id_field() {
        // GameEvent::GameFinished carries game_id; the DTO doesn't expose it
        // (the UI doesn't need it; the runtime tracks the active game on its
        // own). Ensure the variant maps without panic and only carries the
        // winner.
        let evt = GameEvent::GameFinished {
            winner_id: pid(2),
            game_id: GameId::from_uuid(Uuid::nil()),
        };
        let dto = to_event_dto(&evt, pid(1));
        match dto {
            GameEventDto::GameFinished { winner_id } => {
                assert_eq!(winner_id, pid(2).0.to_string());
            }
            other => panic!("expected GameFinished, got {:?}", other),
        }
    }

    #[test]
    fn can_end_turn_only_after_drawing_in_normal() {
        let mut state = three_player_game();
        // current player is dealer (pid 1), phase Normal, drawn = 0 -> false.
        // (after_dealing logic varies; force shape we want.)
        state.current_player_id = pid(1);
        state.phase = TurnPhase::Normal;
        state.drawn_cards_this_turn = 0;
        assert!(!can_end_turn(&state, pid(1)));

        state.drawn_cards_this_turn = 1;
        assert!(can_end_turn(&state, pid(1)));
    }

    #[test]
    fn can_end_turn_false_when_not_your_turn() {
        let mut state = three_player_game();
        state.current_player_id = pid(2);
        state.phase = TurnPhase::Normal;
        state.drawn_cards_this_turn = 1;
        assert!(!can_end_turn(&state, pid(1)));
    }

    #[test]
    fn can_end_turn_false_in_must_cover_phase() {
        let mut state = three_player_game();
        state.current_player_id = pid(1);
        state.drawn_cards_this_turn = 1;
        state.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: CardId::new(),
        };
        assert!(!can_end_turn(&state, pid(1)));
    }

    #[test]
    fn to_view_dto_exposes_only_human_hand() {
        let state = three_player_game();
        let profile_map: HashMap<PlayerId, UserProfile> = HashMap::from([
            (pid(1), human_profile(pid(1))),
            (pid(2), bot_profile(pid(2), BotDifficulty::Intermediate)),
            (pid(3), bot_profile(pid(3), BotDifficulty::Pro)),
        ]);
        let view = to_view_dto(&state, pid(1), &[], &profile_map, None);
        assert_eq!(view.your_player_id, pid(1).0.to_string());
        assert_eq!(view.players.len(), 3);
        assert_eq!(view.players[1].hand_size, state.player(pid(2)).unwrap().hand.len());
        assert_eq!(view.players[2].bot_difficulty.as_deref(), Some("pro"));
        assert_eq!(view.your_hand.len(), state.player(pid(1)).unwrap().hand.len());
        assert_eq!(view.top_discard.id, state.top_discard().unwrap().id.0.to_string());
    }

    #[test]
    fn to_view_dto_round_finished_exposes_winner() {
        let mut state = three_player_game();
        state.phase = TurnPhase::RoundFinished { winner_id: pid(2) };
        let view = to_view_dto(&state, pid(1), &[], &HashMap::new(), None);
        assert_eq!(view.round_winner_id, Some(pid(2).0.to_string()));
        assert_eq!(view.game_winner_id, None);
        assert_eq!(view.phase, "roundFinished");
    }

    #[test]
    fn to_view_dto_game_finished_exposes_winner() {
        let mut state = three_player_game();
        state.phase = TurnPhase::GameFinished { winner_id: pid(2) };
        let view = to_view_dto(&state, pid(1), &[], &HashMap::new(), None);
        assert_eq!(view.game_winner_id, Some(pid(2).0.to_string()));
        assert_eq!(view.phase, "gameFinished");
    }

    #[test]
    fn can_draw_true_before_first_draw_in_normal() {
        let mut state = three_player_game();
        state.current_player_id = pid(1);
        state.phase = TurnPhase::Normal;
        state.drawn_cards_this_turn = 0;
        assert!(can_draw(&state, pid(1)));
    }

    #[test]
    fn can_draw_false_after_drawing_in_normal() {
        let mut state = three_player_game();
        state.current_player_id = pid(1);
        state.phase = TurnPhase::Normal;
        state.drawn_cards_this_turn = 1;
        assert!(!can_draw(&state, pid(1)));
    }

    #[test]
    fn can_draw_false_when_not_your_turn() {
        let mut state = three_player_game();
        state.current_player_id = pid(2);
        state.drawn_cards_this_turn = 0;
        assert!(!can_draw(&state, pid(1)));
    }
}
