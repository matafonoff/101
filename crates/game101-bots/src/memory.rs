use std::collections::HashSet;

use game101_core::{Card, GameEvent, PlayerId, Suit, TurnPhase};

use crate::view::BotPlayerView;

/// Difficulty-driven knobs for what a bot remembers and for how long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemoryPolicy {
    /// Lifetime of an opponent dislike, measured in observed `TurnChanged`
    /// events that move control away from the bot.
    ///
    /// - `Some(0)` -> dislikes immediately expire (effectively disabled).
    /// - `Some(n)` -> decay over `n` opponent-turn ticks.
    /// - `None`    -> persistent until refuted, shuffled, or round-end.
    pub dislike_ttl_turns: Option<u32>,
    /// Whether the bot tracks every `CardId` that has hit the discard pile
    /// since the last shuffle / round-end. Used by Pro for suit-depletion
    /// reasoning when picking a queen's declared suit.
    pub track_discards: bool,
}

impl MemoryPolicy {
    pub fn dummy() -> Self {
        Self { dislike_ttl_turns: Some(0), track_discards: false }
    }

    pub fn intermediate() -> Self {
        Self { dislike_ttl_turns: Some(2), track_discards: false }
    }

    pub fn pro() -> Self {
        Self { dislike_ttl_turns: None, track_discards: true }
    }
}

impl Default for MemoryPolicy {
    fn default() -> Self {
        Self::intermediate()
    }
}

/// Recorded suspicion that `player_id` is suit-out on `suit`, observed by
/// watching them draw voluntarily on a turn where `suit` was the effective
/// (declared or top) suit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpponentDislike {
    pub player_id: PlayerId,
    pub suit: Suit,
    /// `None` for persistent dislikes (Pro). `Some(n)` decays each
    /// observed turn change away from the bot.
    pub remaining_turns: Option<u32>,
}

/// External memory threaded through `BotStrategy::choose_command` and
/// `BotStrategy::observe`. Strategies stay `&self`-pure; the caller owns
/// this struct and feeds events into [`BotMemory::observe`] (typically via
/// the trait's default `observe` delegate).
#[derive(Clone, Debug)]
pub struct BotMemory {
    pub policy: MemoryPolicy,
    pub dislikes: Vec<OpponentDislike>,
    /// Set of every distinct `Card` seen on the discard pile since the last
    /// `DeckShuffled` / `RoundFinished`. Empty unless the policy has
    /// `track_discards = true`. Stored as full `Card` values (rather than
    /// just `CardId`s) so `discarded_count_in_suit` can answer suit-keyed
    /// queries cheaply.
    pub seen_discarded: HashSet<Card>,
}

impl BotMemory {
    pub fn new(policy: MemoryPolicy) -> Self {
        Self { policy, dislikes: Vec::new(), seen_discarded: HashSet::new() }
    }

    /// Update memory from a single observed game event. `view` is the
    /// post-event public view from the bot's seat — its `top_discard`,
    /// `declared_suit`, and `current_player_id` reflect the state *after*
    /// `event` has been applied.
    pub fn observe(&mut self, event: &GameEvent, view: &BotPlayerView) {
        match event {
            GameEvent::CardsDrawn { player_id, .. } => {
                self.observe_cards_drawn(*player_id, view);
            }
            GameEvent::CardPlayed { player_id, card, .. } => {
                self.dislikes
                    .retain(|d| !(d.player_id == *player_id && d.suit == card.suit));
                if self.policy.track_discards {
                    self.seen_discarded.insert(*card);
                }
            }
            GameEvent::TurnChanged { next_player_id } => {
                if *next_player_id != view.player_id {
                    self.tick_dislikes();
                }
            }
            GameEvent::DeckShuffled { .. } => {
                self.seen_discarded.clear();
                self.dislikes.clear();
            }
            GameEvent::RoundFinished { .. } => {
                self.seen_discarded.clear();
                self.dislikes.clear();
            }
            _ => {}
        }
    }

    pub fn opponent_dislikes_suit(&self, player_id: PlayerId, suit: Suit) -> bool {
        self.dislikes
            .iter()
            .any(|d| d.player_id == player_id && d.suit == suit)
    }

    pub fn discarded_count_in_suit(&self, suit: Suit) -> usize {
        self.seen_discarded.iter().filter(|c| c.suit == suit).count()
    }

    fn observe_cards_drawn(&mut self, drawer: PlayerId, view: &BotPlayerView) {
        // A draw is voluntary iff the drawer is whoever's turn it is and
        // the phase is Normal. Penalty draws fire while the playing player
        // (not the drawer) holds the current_player_id seat. MustCoverOwnEight
        // draws are forced reactions, not signals of suit-out behaviour.
        if drawer != view.current_player_id {
            return;
        }
        if !matches!(view.phase, TurnPhase::Normal) {
            return;
        }
        if drawer == view.player_id {
            return; // never record a dislike about the bot itself
        }
        let effective_suit = view.declared_suit.unwrap_or(view.top_discard.suit);
        self.dislikes.push(OpponentDislike {
            player_id: drawer,
            suit: effective_suit,
            remaining_turns: self.policy.dislike_ttl_turns,
        });
    }

    fn tick_dislikes(&mut self) {
        self.dislikes.retain_mut(|d| match d.remaining_turns {
            None => true,
            Some(0) => false,
            Some(ref mut n) => {
                *n -= 1;
                *n > 0
            }
        });
    }
}

impl Default for BotMemory {
    fn default() -> Self {
        Self::new(MemoryPolicy::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{Card, CardId, Direction, PlayerStatus, Rank};
    use uuid::Uuid;

    use crate::view::PublicPlayer;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::new(), suit, rank }
    }

    fn pub_player(id: PlayerId) -> PublicPlayer {
        PublicPlayer { id, hand_size: 4, status: PlayerStatus::Active, total_score: 0 }
    }

    fn base_view(my_id: PlayerId, current: PlayerId, top: Card) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand: Vec::new(),
            players: vec![pub_player(pid(1)), pub_player(pid(2)), pub_player(pid(3))],
            direction: Direction::Clockwise,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: current,
            drawn_cards_this_turn: 0,
        }
    }

    #[test]
    fn voluntary_draw_records_dislike_with_effective_suit_under_declared() {
        let top = card(Suit::Spades, Rank::Nine);
        let mut view = base_view(pid(1), pid(2), top);
        view.declared_suit = Some(Suit::Hearts);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        let evt = GameEvent::CardsDrawn { player_id: pid(2), cards: vec![card(Suit::Clubs, Rank::Six)] };
        mem.observe(&evt, &view);

        assert_eq!(mem.dislikes.len(), 1);
        assert_eq!(mem.dislikes[0].player_id, pid(2));
        assert_eq!(mem.dislikes[0].suit, Suit::Hearts);
        assert_eq!(mem.dislikes[0].remaining_turns, Some(2));
    }

    #[test]
    fn voluntary_draw_records_dislike_with_top_suit_when_no_declared() {
        let top = card(Suit::Diamonds, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        let evt = GameEvent::CardsDrawn { player_id: pid(2), cards: vec![card(Suit::Clubs, Rank::Six)] };
        mem.observe(&evt, &view);

        assert_eq!(mem.dislikes[0].suit, Suit::Diamonds);
    }

    #[test]
    fn penalty_draw_does_not_record_dislike() {
        // current_player_id is P1 (the player who just played a 6); drawer is P2.
        let top = card(Suit::Hearts, Rank::Six);
        let view = base_view(pid(3), pid(1), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        let evt = GameEvent::CardsDrawn { player_id: pid(2), cards: vec![card(Suit::Clubs, Rank::Six)] };
        mem.observe(&evt, &view);
        assert!(mem.dislikes.is_empty());
    }

    #[test]
    fn must_cover_phase_draw_does_not_record_dislike() {
        let top = card(Suit::Hearts, Rank::Eight);
        let mut view = base_view(pid(1), pid(2), top);
        view.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(2),
            eight_card_id: top.id,
        };

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        let evt = GameEvent::CardsDrawn { player_id: pid(2), cards: vec![card(Suit::Clubs, Rank::Six)] };
        mem.observe(&evt, &view);
        assert!(mem.dislikes.is_empty());
    }

    #[test]
    fn voluntary_draw_by_self_not_recorded() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(1), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        let evt = GameEvent::CardsDrawn { player_id: pid(1), cards: vec![card(Suit::Clubs, Rank::Six)] };
        mem.observe(&evt, &view);
        assert!(mem.dislikes.is_empty());
    }

    #[test]
    fn card_played_refutes_matching_suit_dislike() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: Some(2),
        });

        let played = card(Suit::Hearts, Rank::Nine);
        let evt = GameEvent::CardPlayed { player_id: pid(2), card: played, declared_suit: None };
        mem.observe(&evt, &view);

        assert!(mem.dislikes.is_empty());
    }

    #[test]
    fn card_played_does_not_refute_other_suit_dislike() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Clubs,
            remaining_turns: Some(2),
        });

        let played = card(Suit::Hearts, Rank::Nine);
        let evt = GameEvent::CardPlayed { player_id: pid(2), card: played, declared_suit: None };
        mem.observe(&evt, &view);
        assert_eq!(mem.dislikes.len(), 1);
    }

    #[test]
    fn intermediate_dislike_decays_after_two_turn_changes() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: Some(2),
        });

        let tick = GameEvent::TurnChanged { next_player_id: pid(3) };
        mem.observe(&tick, &view);
        assert_eq!(mem.dislikes.len(), 1);

        mem.observe(&tick, &view);
        assert!(mem.dislikes.is_empty(), "second tick expires the dislike");
    }

    #[test]
    fn turn_changed_to_self_does_not_decrement() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: Some(1),
        });

        let to_self = GameEvent::TurnChanged { next_player_id: pid(1) };
        mem.observe(&to_self, &view);
        assert_eq!(mem.dislikes[0].remaining_turns, Some(1));
    }

    #[test]
    fn pro_dislike_persists_across_turn_changes() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::pro());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: None,
        });
        for _ in 0..10 {
            mem.observe(&GameEvent::TurnChanged { next_player_id: pid(3) }, &view);
        }
        assert_eq!(mem.dislikes.len(), 1);
        assert_eq!(mem.dislikes[0].remaining_turns, None);
    }

    #[test]
    fn deck_shuffled_clears_dislikes_and_seen_discarded() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::pro());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: None,
        });
        mem.seen_discarded.insert(card(Suit::Clubs, Rank::Six));

        mem.observe(&GameEvent::DeckShuffled { new_deck: Vec::new() }, &view);
        assert!(mem.dislikes.is_empty());
        assert!(mem.seen_discarded.is_empty());
    }

    #[test]
    fn round_finished_clears_dislikes_and_seen_discarded() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::pro());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: None,
        });
        mem.seen_discarded.insert(card(Suit::Clubs, Rank::Six));

        let evt = GameEvent::RoundFinished {
            winner_id: pid(2),
            round_id: game101_core::RoundId::from_uuid(Uuid::nil()),
        };
        mem.observe(&evt, &view);
        assert!(mem.dislikes.is_empty());
        assert!(mem.seen_discarded.is_empty());
    }

    #[test]
    fn pro_track_discards_records_card_played() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::pro());
        let played = card(Suit::Hearts, Rank::Six);
        let evt = GameEvent::CardPlayed { player_id: pid(2), card: played, declared_suit: None };
        mem.observe(&evt, &view);

        assert!(mem.seen_discarded.contains(&played));
    }

    #[test]
    fn discarded_count_in_suit_counts_correctly() {
        let mut mem = BotMemory::new(MemoryPolicy::pro());
        mem.seen_discarded.insert(card(Suit::Hearts, Rank::Six));
        mem.seen_discarded.insert(card(Suit::Hearts, Rank::Seven));
        mem.seen_discarded.insert(card(Suit::Spades, Rank::Six));

        assert_eq!(mem.discarded_count_in_suit(Suit::Hearts), 2);
        assert_eq!(mem.discarded_count_in_suit(Suit::Spades), 1);
        assert_eq!(mem.discarded_count_in_suit(Suit::Clubs), 0);
    }

    #[test]
    fn intermediate_does_not_track_discards() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = base_view(pid(1), pid(2), top);

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        let played = card(Suit::Hearts, Rank::Six);
        mem.observe(
            &GameEvent::CardPlayed { player_id: pid(2), card: played, declared_suit: None },
            &view,
        );
        assert!(mem.seen_discarded.is_empty());
    }
}
