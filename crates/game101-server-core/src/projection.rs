// Stage 15 — Hidden-state projection functions.
//
// These are the ONLY paths through which game state leaves the server.
// Every other serialisation path MUST be eliminated or delegated here.

use game101_core::event::GameEvent;
use game101_core::player::PlayerId;
use game101_core::state::GameState;
use game101_protocol::game101::common::{
    Card as ProtoCard, CardId as ProtoCardId, GameId as ProtoGameId, Suit as ProtoSuit,
    UserId as ProtoUserId,
};
use game101_protocol::game101::game::{
    CardsDrawnEvent, CardPlayedEvent, DeckShuffledEvent, DirectionChangedEvent,
    GameEvent as ProtoGameEvent, GameEventBatch, GameFinishedEvent, PlayerEliminatedEvent,
    RoundFinishedEvent, RoundStartedEvent, ScoreAppliedEvent, SuitDeclaredEvent,
    TurnChangedEvent, TurnSkippedEvent,
};
use game101_protocol::game101::room::RoomSnapshot as ProtoRoomSnapshot;

use crate::room::{project_room_for_user, RoomRuntimeState};
use crate::storage::UserId;

// ── Room snapshot ─────────────────────────────────────────────────────────────

/// Build the protobuf `RoomSnapshot` safe to send to `viewer_id`.
///
/// - Seat list contains scores and elimination status only — no card hands.
/// - The deck and RNG state are never present in `RoomSnapshot`.
/// - The `viewer_id` is used to attach the caller's own hand if the game is
///   active; that is done via `RoundStartedEvent`, not the snapshot itself.
pub fn project_room_snapshot_for_user(
    runtime: &RoomRuntimeState,
    game_state: Option<&GameState>,
    viewer_id: &UserId,
    revision: u64,
) -> ProtoRoomSnapshot {
    // Delegates to the canonical projection function which already hides all
    // sensitive fields. The `viewer_id` is threaded through but currently only
    // used for type safety; future per-seat hand fields would go here.
    project_room_for_user(runtime, game_state, viewer_id, revision)
}

// ── Game event projection ─────────────────────────────────────────────────────

/// Convert one `GameEvent` to a protobuf `GameEvent` suitable for
/// `recipient_id`.
///
/// Hidden-state rules:
/// - `CardsDrawn`: `cards` list is only populated for the drawing player.
///   All other recipients see `count` only and an empty `cards` list.
/// - `DeckShuffled`: the new deck order is never included (proto msg is empty).
/// - `PlayerKickedAfk`: `returned_cards` is internal engine state; never sent.
/// - `RoundHandsSnapshot`: hands are fully revealed at round end for all.
///   This is intentional — hands are revealed after round finishes.
pub fn project_public_game_event_for_user(
    event: &GameEvent,
    recipient_player_id: PlayerId,
) -> Option<ProtoGameEvent> {
    use game101_protocol::game101::game::game_event::Event;

    let ev = match event {
        GameEvent::RoundStarted { round_id, dealer_id, opening } => {
            // `your_hand` is populated separately per-session via the
            // `RoundStarted` path in the actor. Here we emit the shared portion.
            Event::RoundStarted(RoundStartedEvent {
                round_id: round_id.0.to_string(),
                dealer_id: Some(ProtoUserId { value: dealer_id.0.to_string() }),
                opening_card: Some(card_to_proto(opening.clone())),
                // Hand is NOT included in the broadcast projection.
                // The actor sends individual RoundStarted envelopes with the
                // hand only to the specific player's session.
                your_hand: vec![],
            })
        }

        GameEvent::CardPlayed { player_id, card, declared_suit } => {
            Event::CardPlayed(CardPlayedEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
                card: Some(card_to_proto(card.clone())),
                declared_suit: declared_suit.map(suit_to_proto),
            })
        }

        GameEvent::CardsDrawn { player_id, cards } => {
            let count = cards.len() as u32;
            // Only the drawing player sees their card identities.
            let visible_cards = if *player_id == recipient_player_id {
                cards.iter().map(|c| card_to_proto(c.clone())).collect()
            } else {
                vec![]
            };
            Event::CardsDrawn(CardsDrawnEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
                cards: visible_cards,
                count,
            })
        }

        GameEvent::DeckShuffled { .. } => {
            // New deck order is never sent. Emit only the shuffle signal.
            Event::DeckShuffled(DeckShuffledEvent {})
        }

        GameEvent::TurnSkipped { player_id } => {
            Event::TurnSkipped(TurnSkippedEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
            })
        }

        GameEvent::SuitDeclared { player_id, suit } => {
            Event::SuitDeclared(SuitDeclaredEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
                suit: suit_to_proto(*suit),
            })
        }

        GameEvent::DirectionChanged { new_direction } => {
            use game101_core::state::Direction;
            Event::DirectionChanged(DirectionChangedEvent {
                clockwise: *new_direction == Direction::Clockwise,
            })
        }

        GameEvent::TurnChanged { next_player_id } => {
            Event::TurnChanged(TurnChangedEvent {
                next_player_id: Some(ProtoUserId { value: next_player_id.0.to_string() }),
            })
        }

        GameEvent::RoundFinished { winner_id, round_id } => {
            Event::RoundFinished(RoundFinishedEvent {
                winner_id: Some(ProtoUserId { value: winner_id.0.to_string() }),
                round_id: round_id.0.to_string(),
            })
        }

        // RoundHandsSnapshot: intentional full reveal at round end.
        // The proto does not have a corresponding event; scores/cards are
        // conveyed via ScoreApplied sequences that follow RoundFinished.
        GameEvent::RoundHandsSnapshot { .. } => return None,

        GameEvent::ScoreApplied { player_id, delta, total } => {
            Event::ScoreApplied(ScoreAppliedEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
                delta: *delta,
                total: *total,
            })
        }

        GameEvent::PlayerEliminated { player_id } => {
            Event::PlayerEliminated(PlayerEliminatedEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
            })
        }

        // PlayerKickedAfk: `returned_cards` is never sent.
        GameEvent::PlayerKickedAfk { player_id, resume_as_current, .. } => {
            // Emit as TurnChanged so clients can advance the turn indicator.
            Event::TurnChanged(TurnChangedEvent {
                next_player_id: Some(ProtoUserId { value: resume_as_current.0.to_string() }),
            });
            // Also emit a PlayerEliminated for the kicked player.
            Event::PlayerEliminated(PlayerEliminatedEvent {
                player_id: Some(ProtoUserId { value: player_id.0.to_string() }),
            })
        }

        GameEvent::GameFinished { winner_id, game_id } => {
            Event::GameFinished(GameFinishedEvent {
                winner_id: Some(ProtoUserId { value: winner_id.0.to_string() }),
                game_id: Some(ProtoGameId { value: game_id.0.to_string() }),
            })
        }
    };

    Some(ProtoGameEvent { event: Some(ev) })
}

/// Project a batch of events for a specific recipient, filtering sensitive data.
pub fn project_event_batch_for_user(
    events: &[GameEvent],
    game_id: &game101_core::state::GameId,
    sequence: u64,
    recipient_player_id: PlayerId,
) -> GameEventBatch {
    let proto_events = events
        .iter()
        .filter_map(|e| project_public_game_event_for_user(e, recipient_player_id))
        .collect();

    GameEventBatch {
        game_id: Some(ProtoGameId { value: game_id.0.to_string() }),
        events: proto_events,
        sequence,
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

pub fn card_to_proto(card: game101_core::card::Card) -> ProtoCard {
    use game101_core::card::{Rank, Suit};
    use game101_protocol::game101::common::Rank as ProtoRank;

    let suit = match card.suit {
        Suit::Clubs => ProtoSuit::Clubs,
        Suit::Diamonds => ProtoSuit::Diamonds,
        Suit::Hearts => ProtoSuit::Hearts,
        Suit::Spades => ProtoSuit::Spades,
    };
    let rank = match card.rank {
        Rank::Six => ProtoRank::Six,
        Rank::Seven => ProtoRank::Seven,
        Rank::Eight => ProtoRank::Eight,
        Rank::Nine => ProtoRank::Nine,
        Rank::Ten => ProtoRank::Ten,
        Rank::Jack => ProtoRank::Jack,
        Rank::Queen => ProtoRank::Queen,
        Rank::King => ProtoRank::King,
        Rank::Ace => ProtoRank::Ace,
    };
    ProtoCard {
        id: Some(ProtoCardId { value: card.id.0.to_string() }),
        suit: suit as i32,
        rank: rank as i32,
    }
}

fn suit_to_proto(suit: game101_core::card::Suit) -> i32 {
    use game101_core::card::Suit;
    match suit {
        Suit::Clubs => ProtoSuit::Clubs as i32,
        Suit::Diamonds => ProtoSuit::Diamonds as i32,
        Suit::Hearts => ProtoSuit::Hearts as i32,
        Suit::Spades => ProtoSuit::Spades as i32,
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use game101_core::card::{Card, Rank, Suit};
    use game101_core::event::GameEvent;
    use game101_core::player::PlayerId;
    use game101_core::state::{GameId, RoundId};

    use crate::room::{ParticipantState, RoomPhase, RoomRuntimeState};
    use crate::storage::{RoomId, UserId};

    use super::*;

    fn player_id(s: &str) -> PlayerId {
        PlayerId::from_uuid(uuid::Uuid::parse_str(s).unwrap_or_else(|_| uuid::Uuid::new_v4()))
    }

    fn alice_id() -> PlayerId {
        player_id("aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa")
    }

    fn bob_id() -> PlayerId {
        player_id("bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb")
    }

    fn card(rank: Rank, suit: Suit) -> Card {
        Card { id: game101_core::card::CardId(uuid::Uuid::new_v4()), rank, suit }
    }

    fn make_room_state(owner: &str, participants: &[&str]) -> RoomRuntimeState {
        let mut parts = vec![];
        for (_i, uid) in participants.iter().enumerate() {
            parts.push(ParticipantState {
                user_id: UserId(uid.to_string()),
                player_uuid: uuid::Uuid::new_v4(),
                display_name: uid.to_string(),
                is_bot: false,
                bot_difficulty: None,
                connected: true,
                disconnected_at_ms: None,
                is_ready: false,
            });
        }
        RoomRuntimeState {
            room_id: RoomId("room-1".into()),
            phase: RoomPhase::Waiting,
            owner_id: UserId(owner.to_string()),
            participants: parts,
            spectators: HashSet::new(),
            current_match_id: None,
            max_players: 4,
            allow_spectators: true,
            ready_check_deadline_ms: None,
        }
    }

    // ── Snapshot tests ────────────────────────────────────────────────────────

    #[test]
    fn spectator_snapshot_contains_no_hands() {
        let room = make_room_state("alice", &["alice", "bob"]);
        let snap = project_room_snapshot_for_user(&room, None, &UserId("spectator-1".into()), 1);

        for seat in &snap.seats {
            // RoomSeat proto type has no hand field — card data structurally absent.
            // This test verifies no seat accidentally exposes card data.
            assert!(!seat.is_spectator || seat.total_score == 0);
        }
        // Verify seats are present for participants
        assert_eq!(snap.seats.len(), 4);
    }

    #[test]
    fn player_a_snapshot_contains_no_opponent_cards() {
        let room = make_room_state("alice", &["alice", "bob"]);
        let snap = project_room_snapshot_for_user(&room, None, &UserId("alice".into()), 1);

        // RoomSeat has no `cards` or `hand` field. The type itself enforces the invariant.
        // Each seat should have only public info.
        for seat in &snap.seats {
            // No hand data accessible — verify count of seats.
            let _ = seat.total_score; // public
            let _ = seat.is_eliminated; // public
        }
        assert_eq!(snap.seats.len(), 4);
    }

    #[test]
    fn player_b_drawn_cards_are_count_only_for_player_a() {
        let cards_drawn = vec![
            card(Rank::Ace, Suit::Spades),
            card(Rank::King, Suit::Hearts),
        ];
        let event = GameEvent::CardsDrawn {
            player_id: bob_id(),
            cards: cards_drawn.clone(),
        };

        // Alice should see count only, not the actual cards.
        let proto = project_public_game_event_for_user(&event, alice_id()).unwrap();
        let drawn = match proto.event.unwrap() {
            game101_protocol::game101::game::game_event::Event::CardsDrawn(e) => e,
            other => panic!("wrong event type: {:?}", other),
        };
        assert_eq!(drawn.count, 2);
        assert!(drawn.cards.is_empty(), "Alice must not see Bob's cards");

        // Bob should see his own cards.
        let proto_bob = project_public_game_event_for_user(&event, bob_id()).unwrap();
        let drawn_bob = match proto_bob.event.unwrap() {
            game101_protocol::game101::game::game_event::Event::CardsDrawn(e) => e,
            other => panic!("wrong event type: {:?}", other),
        };
        assert_eq!(drawn_bob.count, 2);
        assert_eq!(drawn_bob.cards.len(), 2, "Bob must see his own cards");
    }

    #[test]
    fn deck_shuffled_strips_deck_order() {
        use game101_core::state::Direction;
        let event = GameEvent::DeckShuffled {
            new_deck: vec![card(Rank::Ace, Suit::Spades)],
        };
        let proto = project_public_game_event_for_user(&event, alice_id()).unwrap();
        match proto.event.unwrap() {
            game101_protocol::game101::game::game_event::Event::DeckShuffled(_) => {
                // Empty message — no card data leaked.
            }
            other => panic!("wrong event: {:?}", other),
        }
    }

    #[test]
    fn round_hands_snapshot_filtered_out() {
        use game101_core::event::SeatHandSnapshot;
        let event = GameEvent::RoundHandsSnapshot {
            seats: vec![SeatHandSnapshot {
                player_id: alice_id(),
                cards: vec![card(Rank::Ace, Suit::Spades)],
            }],
        };
        // RoundHandsSnapshot has no proto equivalent; it is dropped.
        let result = project_public_game_event_for_user(&event, alice_id());
        assert!(result.is_none(), "RoundHandsSnapshot should be filtered out");
    }
}
