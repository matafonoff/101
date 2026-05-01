use game101_core::{
    Card, Direction, GameState, PlayerId, PlayerStatus, Suit, TurnPhase,
};

use crate::error::BotError;

/// Public-only snapshot of one opponent (or the bot itself), as visible from
/// any seat at the table. Contains nothing hidden — no hand contents, just
/// counts and identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicPlayer {
    pub id: PlayerId,
    pub hand_size: usize,
    pub status: PlayerStatus,
    pub total_score: i32,
}

/// What a bot is allowed to see when choosing its next command.
///
/// Built from a real `GameState` via [`BotPlayerView::from_state`]. Strategies
/// are pure functions of this view plus their external `BotMemory`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotPlayerView {
    pub player_id: PlayerId,
    pub hand: Vec<Card>,
    /// Seat order from the underlying `GameState`. Includes the bot itself.
    pub players: Vec<PublicPlayer>,
    pub direction: Direction,
    pub top_discard: Card,
    pub discard_pile: Vec<Card>,
    pub declared_suit: Option<Suit>,
    pub phase: TurnPhase,
    pub current_player_id: PlayerId,
    pub drawn_cards_this_turn: u32,
}

impl BotPlayerView {
    /// Build a view for `player_id` from the engine's `GameState`.
    ///
    /// Errors if the player isn't seated or the discard pile is empty (the
    /// latter is a structural invariant from `start_new_game` — a bot should
    /// never be asked to act before the opening card is on the pile).
    pub fn from_state(state: &GameState, player_id: PlayerId) -> Result<Self, BotError> {
        let me = state
            .player(player_id)
            .ok_or(BotError::InvalidView("player not seated"))?;
        let top_discard = state
            .top_discard()
            .copied()
            .ok_or(BotError::InvalidView("empty discard pile"))?;

        let players = state
            .players
            .iter()
            .map(|p| PublicPlayer {
                id: p.id,
                hand_size: p.hand.len(),
                status: p.status,
                total_score: p.total_score,
            })
            .collect();

        Ok(Self {
            player_id,
            hand: me.hand.clone(),
            players,
            direction: state.direction,
            top_discard,
            discard_pile: state.discard_pile.clone(),
            declared_suit: state.declared_suit,
            phase: state.phase.clone(),
            current_player_id: state.current_player_id,
            drawn_cards_this_turn: state.drawn_cards_this_turn,
        })
    }

    pub fn active_players_count(&self) -> usize {
        self.players
            .iter()
            .filter(|p| p.status == PlayerStatus::Active)
            .count()
    }

    /// Look up an opponent (or self) by id.
    pub fn opponent(&self, id: PlayerId) -> Option<&PublicPlayer> {
        self.players.iter().find(|p| p.id == id)
    }

    /// Next active player after the bot in the given `direction`. Walks the
    /// seat ring, skipping eliminated seats. Returns `None` if the bot's seat
    /// isn't found, or if no other active seat exists.
    fn neighbour_in(&self, direction: Direction) -> Option<PlayerId> {
        let from = self.players.iter().position(|p| p.id == self.player_id)?;
        let n = self.players.len();
        if n == 0 {
            return None;
        }
        let step = direction.step();
        let n_isize = n as isize;
        let mut i = from as isize;
        for _ in 0..n {
            i = (i + step).rem_euclid(n_isize);
            let idx = i as usize;
            if self.players[idx].status == PlayerStatus::Active && idx != from {
                return Some(self.players[idx].id);
            }
        }
        None
    }

    /// Next active player from the bot's seat in the *current* direction.
    pub fn next_player_id(&self) -> Option<PlayerId> {
        self.neighbour_in(self.direction)
    }

    /// Active player whose turn lands just before the bot's (i.e. the next
    /// player in the *reversed* direction).
    pub fn previous_player_id(&self) -> Option<PlayerId> {
        self.neighbour_in(self.direction.reversed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{
        CardId, NewGameOptions, NewPlayer, PlayerKind, Rank, Rules, Suit, start_new_game,
    };
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use uuid::Uuid;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::new(), suit, rank }
    }

    fn build_game_state() -> GameState {
        let opts = NewGameOptions {
            rules: Rules::default(),
            players: vec![
                NewPlayer { id: pid(1), display_name: "P1".into(), kind: PlayerKind::Human },
                NewPlayer { id: pid(2), display_name: "P2".into(), kind: PlayerKind::Bot },
                NewPlayer { id: pid(3), display_name: "P3".into(), kind: PlayerKind::Bot },
            ],
            dealer_id: Some(pid(1)),
        };
        let mut rng = StdRng::seed_from_u64(0xC0FFEE);
        let (state, _events) = start_new_game(opts, &mut rng).expect("start new game");
        state
    }

    #[test]
    fn from_state_builds_view_from_player() {
        let state = build_game_state();
        let view = BotPlayerView::from_state(&state, pid(2)).expect("view ok");
        assert_eq!(view.player_id, pid(2));
        assert_eq!(view.players.len(), 3);
        assert_eq!(view.players[0].id, pid(1));
        assert_eq!(view.players[1].id, pid(2));
        assert_eq!(view.players[2].id, pid(3));
        assert_eq!(view.hand, state.player(pid(2)).unwrap().hand);
        assert_eq!(view.top_discard, *state.top_discard().unwrap());
        assert_eq!(view.direction, state.direction);
        assert_eq!(view.current_player_id, state.current_player_id);
    }

    #[test]
    fn from_state_includes_full_discard_pile() {
        let mut state = build_game_state();
        let extra = card(Suit::Clubs, Rank::Nine);
        state.discard_pile.push(extra);
        let view = BotPlayerView::from_state(&state, pid(1)).expect("view ok");
        assert_eq!(view.discard_pile, state.discard_pile);
        assert_eq!(view.discard_pile.last().copied(), Some(extra));
    }

    #[test]
    fn from_state_unknown_player_invalid_view() {
        let state = build_game_state();
        let err = BotPlayerView::from_state(&state, pid(42)).unwrap_err();
        assert_eq!(err, BotError::InvalidView("player not seated"));
    }

    #[test]
    fn from_state_empty_discard_invalid_view() {
        let mut state = build_game_state();
        state.discard_pile.clear();
        let err = BotPlayerView::from_state(&state, pid(1)).unwrap_err();
        assert_eq!(err, BotError::InvalidView("empty discard pile"));
    }

    fn manual_view(
        my_id: PlayerId,
        players: Vec<PublicPlayer>,
        direction: Direction,
    ) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand: Vec::new(),
            players,
            direction,
            top_discard: card(Suit::Hearts, Rank::Nine),
            discard_pile: vec![card(Suit::Hearts, Rank::Nine)],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: my_id,
            drawn_cards_this_turn: 0,
        }
    }

    fn pub_player(id: PlayerId, status: PlayerStatus) -> PublicPlayer {
        PublicPlayer { id, hand_size: 1, status, total_score: 0 }
    }

    #[test]
    fn next_player_id_walks_direction_skipping_eliminated() {
        let players = vec![
            pub_player(pid(1), PlayerStatus::Active),
            pub_player(pid(2), PlayerStatus::Eliminated),
            pub_player(pid(3), PlayerStatus::Active),
        ];
        let view = manual_view(pid(1), players, Direction::Clockwise);
        assert_eq!(view.next_player_id(), Some(pid(3)));
    }

    #[test]
    fn previous_player_id_walks_reverse_direction_skipping_eliminated() {
        let players = vec![
            pub_player(pid(1), PlayerStatus::Active),
            pub_player(pid(2), PlayerStatus::Eliminated),
            pub_player(pid(3), PlayerStatus::Active),
        ];
        let view = manual_view(pid(1), players, Direction::Clockwise);
        assert_eq!(view.previous_player_id(), Some(pid(3)));
    }

    #[test]
    fn next_player_id_none_when_only_active() {
        let players = vec![
            pub_player(pid(1), PlayerStatus::Active),
            pub_player(pid(2), PlayerStatus::Eliminated),
        ];
        let view = manual_view(pid(1), players, Direction::Clockwise);
        assert_eq!(view.next_player_id(), None);
        assert_eq!(view.previous_player_id(), None);
    }

    #[test]
    fn active_players_count_excludes_eliminated() {
        let players = vec![
            pub_player(pid(1), PlayerStatus::Active),
            pub_player(pid(2), PlayerStatus::Eliminated),
            pub_player(pid(3), PlayerStatus::Active),
        ];
        let view = manual_view(pid(1), players, Direction::Clockwise);
        assert_eq!(view.active_players_count(), 2);
    }
}
