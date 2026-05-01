use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::card::{Card, CardId, Suit};
use crate::player::{PlayerId, PlayerState, PlayerStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GameId(pub Uuid);

impl GameId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl Default for GameId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RoundId(pub Uuid);

impl RoundId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn from_uuid(uuid: Uuid) -> Self {
        Self(uuid)
    }
}

impl Default for RoundId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Clockwise,
    CounterClockwise,
}

impl Direction {
    pub fn reversed(self) -> Self {
        match self {
            Self::Clockwise => Self::CounterClockwise,
            Self::CounterClockwise => Self::Clockwise,
        }
    }

    pub fn step(self) -> isize {
        match self {
            Self::Clockwise => 1,
            Self::CounterClockwise => -1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TurnPhase {
    Normal,
    MustCoverOwnEight {
        player_id: PlayerId,
        eight_card_id: CardId,
    },
    ChooseSuit {
        player_id: PlayerId,
        queen_card_id: CardId,
    },
    RoundFinished {
        winner_id: PlayerId,
    },
    GameFinished {
        winner_id: PlayerId,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameState {
    pub id: GameId,
    pub round_id: RoundId,
    pub players: Vec<PlayerState>,
    pub dealer_id: PlayerId,
    pub current_player_id: PlayerId,
    pub direction: Direction,
    pub deck: Vec<Card>,
    pub discard_pile: Vec<Card>,
    pub declared_suit: Option<Suit>,
    pub phase: TurnPhase,
    pub round_number: u32,
    pub drawn_cards_this_turn: u32,
}

/// Walk one step in `dir` from `from` skipping eliminated players.
///
/// Returns the index of the next active player. If only one active player
/// exists, returns `from` (after a full lap).
pub(crate) fn next_active_index(
    players: &[PlayerState],
    from: usize,
    dir: Direction,
) -> usize {
    debug_assert!(!players.is_empty(), "next_active_index needs at least one player");
    let n = players.len() as isize;
    let mut i = from as isize;
    loop {
        i = (i + dir.step()).rem_euclid(n);
        let idx = i as usize;
        if players[idx].status == PlayerStatus::Active {
            return idx;
        }
        if idx == from {
            return idx;
        }
    }
}

impl GameState {
    pub fn top_discard(&self) -> Option<&Card> {
        self.discard_pile.last()
    }

    pub fn active_players_count(&self) -> usize {
        self.players
            .iter()
            .filter(|p| p.status == PlayerStatus::Active)
            .count()
    }

    pub fn is_duel(&self) -> bool {
        self.active_players_count() == 2
    }

    pub fn player(&self, id: PlayerId) -> Option<&PlayerState> {
        self.players.iter().find(|p| p.id == id)
    }

    pub fn player_mut(&mut self, id: PlayerId) -> Option<&mut PlayerState> {
        self.players.iter_mut().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::Rank;
    use crate::player::PlayerKind;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn make_card(rank: Rank, suit: Suit) -> Card {
        Card {
            id: CardId::new(),
            suit,
            rank,
        }
    }

    fn stub_player(id: PlayerId, status: PlayerStatus) -> PlayerState {
        PlayerState {
            id,
            display_name: "Stub".to_string(),
            kind: PlayerKind::Bot,
            status,
            hand: Vec::new(),
            total_score: 0,
        }
    }

    fn stub_state(players: Vec<PlayerState>, discard_pile: Vec<Card>) -> GameState {
        let dealer = players.first().expect("at least one player").id;
        GameState {
            id: GameId::from_uuid(Uuid::nil()),
            round_id: RoundId::from_uuid(Uuid::nil()),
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

    #[test]
    fn direction_reversed_is_involutive() {
        assert_eq!(Direction::Clockwise.reversed(), Direction::CounterClockwise);
        assert_eq!(Direction::CounterClockwise.reversed(), Direction::Clockwise);
        assert_eq!(
            Direction::Clockwise.reversed().reversed(),
            Direction::Clockwise,
        );
    }

    #[test]
    fn direction_step_signed() {
        assert_eq!(Direction::Clockwise.step(), 1);
        assert_eq!(Direction::CounterClockwise.step(), -1);
    }

    #[test]
    fn active_players_count_skips_eliminated() {
        let players = vec![
            stub_player(pid(1), PlayerStatus::Active),
            stub_player(pid(2), PlayerStatus::Active),
            stub_player(pid(3), PlayerStatus::Eliminated),
        ];
        let state = stub_state(players, Vec::new());
        assert_eq!(state.active_players_count(), 2);
        assert!(state.is_duel());
    }

    #[test]
    fn top_discard_returns_last_card() {
        let players = vec![stub_player(pid(1), PlayerStatus::Active)];
        let bottom = make_card(Rank::Six, Suit::Clubs);
        let top = make_card(Rank::King, Suit::Spades);
        let state = stub_state(players, vec![bottom.clone(), top.clone()]);

        assert_eq!(state.top_discard(), Some(&top));
    }

    #[test]
    fn top_discard_empty_pile() {
        let players = vec![stub_player(pid(1), PlayerStatus::Active)];
        let state = stub_state(players, Vec::new());
        assert_eq!(state.top_discard(), None);
    }

    #[test]
    fn player_lookup() {
        let players = vec![
            stub_player(pid(1), PlayerStatus::Active),
            stub_player(pid(2), PlayerStatus::Active),
        ];
        let mut state = stub_state(players, Vec::new());

        assert!(state.player(pid(1)).is_some());
        assert!(state.player(pid(99)).is_none());

        if let Some(p) = state.player_mut(pid(2)) {
            p.total_score = 42;
        }
        assert_eq!(state.player(pid(2)).unwrap().total_score, 42);
    }

    #[test]
    fn game_round_id_serde_round_trip() {
        let game_id = GameId::from_uuid(Uuid::nil());
        let round_id = RoundId::from_uuid(Uuid::nil());

        let g_json = serde_json::to_string(&game_id).expect("serialize GameId");
        let r_json = serde_json::to_string(&round_id).expect("serialize RoundId");

        let g_back: GameId = serde_json::from_str(&g_json).expect("deserialize GameId");
        let r_back: RoundId = serde_json::from_str(&r_json).expect("deserialize RoundId");

        assert_eq!(game_id, g_back);
        assert_eq!(round_id, r_back);
    }
}
