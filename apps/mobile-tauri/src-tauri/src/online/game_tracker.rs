// Online game state tracker.
//
// Receives personalised `GameEventBatch` proto messages from the server
// (delivered via user-inbox zenoh topic) and applies them to an in-memory
// view that mirrors `LocalGameViewDto` — the same JSON shape the local-game
// store and `GameTableComponent` expect.

use std::collections::HashMap;
use std::io::Write as _;

use prost::Message as _;

// #region agent log
fn dbg_log(hypothesis: &str, loc: &str, msg: &str, data: serde_json::Value) {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64).unwrap_or(0);
    let line = serde_json::json!({"sessionId":"c318cc","hypothesisId":hypothesis,"location":loc,"message":msg,"data":data,"timestamp":ts,"runId":"post-fix"});
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
        let _ = writeln!(f, "{}", line);
    }
}
// #endregion

use game101_protocol::game101::envelope::server_envelope::Payload as SPayload;
use game101_protocol::game101::envelope::ServerEnvelope;
use game101_protocol::game101::game::game_event::Event as GEvent;

use crate::game::dto::{CardDto, GameEventDto, LocalGameViewDto, PlayerRevealedHandDto, PlayerViewDto};

// ── Internal state ────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
struct PlayerTracked {
    /// Internal player UUID (used in game events).
    player_id: String,
    display_name: String,
    is_bot: bool,
    hand_size: usize,
    total_score: i32,
    is_eliminated: bool,
    ready_for_next_round: bool,
}

#[derive(Default)]
pub struct OnlineGameTracker {
    /// PlayerId UUID of the current viewer (populated from RoomSnapshot seats).
    pub my_player_id: Option<String>,
    players: Vec<PlayerTracked>,
    your_hand: Vec<CardDto>,
    discard_stack: Vec<CardDto>,
    current_player_id: Option<String>,
    declared_suit: Option<String>,
    phase: String,
    round_number: u32,
    can_draw: bool,
    can_end_turn: bool,
    round_winner_id: Option<String>,
    game_winner_id: Option<String>,
    last_events: Vec<GameEventDto>,
    revealed_hands: Option<Vec<PlayerRevealedHandDto>>,
    /// Stores the last GameEventBatch bytes if they arrived before init_from_seats.
    /// Replayed in init_from_seats to recover from the race condition.
    pending_event_bytes: Option<Vec<u8>>,
}

impl OnlineGameTracker {
    pub fn new() -> Self {
        Self {
            phase: "normal".to_string(),
            ..Default::default()
        }
    }

    /// Returns the current view if the tracker has enough state (used after init_from_seats).
    pub fn current_view(&self) -> Option<LocalGameViewDto> {
        self.to_view_dto()
    }

    /// Call when the room enters InGame so we know who "I" am and can map seat UUIDs.
    /// Returns a view DTO if pending game events were waiting for this init (race recovery).
    pub fn init_from_seats(&mut self, my_user_id: &str, seats: &[SeatInfo]) -> Option<LocalGameViewDto> {
        self.players = seats
            .iter()
            .filter(|s| s.user_id.is_some())
            .map(|s| PlayerTracked {
                player_id: s.player_uuid.clone(),
                display_name: s.display_name.clone(),
                is_bot: s.is_bot,
                hand_size: 0,
                total_score: 0,
                is_eliminated: false,
                ready_for_next_round: false,
            })
            .collect();

        // My player_id is the UUID in the seat matching my user_id.
        self.my_player_id = seats
            .iter()
            .find(|s| s.user_id.as_deref() == Some(my_user_id))
            .map(|s| s.player_uuid.clone());

        // #region agent log
        dbg_log("A", "game_tracker.rs:init_from_seats", "init done", serde_json::json!({
            "my_player_id": self.my_player_id,
            "players_count": self.players.len(),
            "pending_bytes": self.pending_event_bytes.is_some(),
        }));
        // #endregion

        // Replay events that arrived before we knew our player UUID.
        if let Some(bytes) = self.pending_event_bytes.take() {
            let env = ServerEnvelope::decode(bytes.as_slice()).ok()?;
            return self.apply_envelope(env);
        }
        None
    }

    /// Try to decode raw protobuf bytes as a `ServerEnvelope` containing
    /// `GameEvents`. Returns the updated view DTO on success.
    pub fn apply_bytes(&mut self, bytes: &[u8]) -> Option<LocalGameViewDto> {
        // If we haven't been initialised yet, stash the bytes for replay in
        // init_from_seats and return None — do NOT partially apply the events
        // (partial application causes double-increment of round_number etc.).
        if self.my_player_id.is_none() {
            self.pending_event_bytes = Some(bytes.to_vec());
            return None;
        }
        let env = ServerEnvelope::decode(bytes).ok()?;
        self.apply_envelope(env)
    }

    fn apply_envelope(&mut self, env: ServerEnvelope) -> Option<LocalGameViewDto> {
        match env.payload? {
            SPayload::GameEvents(batch) => {
                self.last_events.clear();
                self.revealed_hands = None;

                for proto_event in batch.events {
                    self.apply_proto_event(proto_event);
                }

                // #region agent log
                let view_ok = self.to_view_dto().is_some();
                dbg_log("A", "game_tracker.rs:apply_envelope", "after applying events", serde_json::json!({
                    "my_player_id": self.my_player_id,
                    "players_count": self.players.len(),
                    "discard_stack_len": self.discard_stack.len(),
                    "your_hand_len": self.your_hand.len(),
                    "view_dto_ok": view_ok,
                }));
                // #endregion

                Some(self.to_view_dto()?)
            }
            _ => None,
        }
    }

    fn apply_proto_event(&mut self, ev: game101_protocol::game101::game::GameEvent) {
        let Some(inner) = ev.event else { return };
        match inner {
            GEvent::RoundStarted(rs) => {
                self.round_number += 1;
                self.declared_suit = None;
                self.round_winner_id = None;
                self.game_winner_id = None;
                self.can_draw = true;
                self.can_end_turn = false;
                self.revealed_hands = None;

                // Discard: opening card
                if let Some(card) = rs.opening_card {
                    let dto = card_proto_to_dto(&card);
                    // If the opening card is an 8, the dealer must cover it immediately.
                    self.phase = if dto.rank == "eight" {
                        "mustCoverOwnEight".to_string()
                    } else {
                        "normal".to_string()
                    };
                    self.discard_stack = vec![dto];
                } else {
                    self.phase = "normal".to_string();
                }

                // Your hand
                self.your_hand = rs.your_hand.iter().map(card_proto_to_dto).collect();

                // Set all hand sizes to deal count (estimated from your hand)
                let deal_size = self.your_hand.len();
                for p in &mut self.players {
                    p.hand_size = deal_size;
                    p.is_eliminated = false;
                    p.ready_for_next_round = false;
                }

                // #region agent log
                {
                    use std::io::Write;
                    let ids: Vec<String> = self.your_hand.iter().map(|c| format!("{}_{}", c.rank, c.suit)).collect();
                    let dupes: Vec<String> = {
                        let mut seen = std::collections::HashMap::new();
                        for k in &ids { *seen.entry(k.clone()).or_insert(0u32) += 1; }
                        seen.into_iter().filter(|(_, n)| *n > 1).map(|(k, _)| k).collect()
                    };
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                        let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"game_tracker.rs:RoundStarted\",\"message\":\"hand set\",\"data\":{{\"round\":{},\"hand_len\":{},\"ids\":{:?},\"dupes\":{:?}}},\"timestamp\":{},\"hypothesisId\":\"DUPH2H5\",\"runId\":\"fix3\"}}", self.round_number, self.your_hand.len(), ids, dupes, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                    }
                }
                // #endregion
                self.last_events.push(GameEventDto::RoundStarted {
                    round_id: rs.round_id.clone(),
                    dealer_id: rs.dealer_id.as_ref().map(|u| u.value.clone()).unwrap_or_default(),
                    opening: self.discard_stack.last().cloned().unwrap_or_else(|| dummy_card()),
                });
            }
            GEvent::CardPlayed(cp) => {
                let pid = cp.player_id.as_ref().map(|u| u.value.as_str()).unwrap_or("");
                let card = cp.card.as_ref().map(card_proto_to_dto).unwrap_or_else(dummy_card);
                let suit_str = cp.declared_suit.map(suit_i32_to_str);

                self.discard_stack.push(card.clone());
                if let Some(ref s) = suit_str {
                    self.declared_suit = Some(s.clone());
                } else {
                    self.declared_suit = None;
                }

                // MustCoverOwnEight phase tracking:
                // - Playing an 8 enters the phase (same player must keep playing).
                // - Playing any other card while in the phase exits it (the covering card).
                // TurnChanged fires only AFTER the phase exits; never during it.
                if card.rank == "eight" {
                    self.phase = "mustCoverOwnEight".to_string();
                    // Reset draw/end-turn flags regardless of what phase preceded the 8
                    // (e.g. player drew in normal phase first → can_end_turn was true).
                    self.can_draw = true;
                    self.can_end_turn = false;
                } else if self.phase == "mustCoverOwnEight" {
                    self.phase = "normal".to_string();
                }
                // #region agent log
                {
                    use std::io::Write;
                    let is_me = self.my_player_id.as_deref() == Some(pid);
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                        let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"game_tracker.rs:CardPlayed\",\"message\":\"card played\",\"data\":{{\"pid\":\"{}\",\"is_me\":{},\"rank\":\"{}\",\"suit\":\"{}\",\"phase_after\":\"{}\"}},\"timestamp\":{},\"hypothesisId\":\"8PHASE\",\"runId\":\"fix3\"}}", pid, is_me, card.rank, card.suit, self.phase, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                    }
                }
                // #endregion

                if let Some(p) = self.players.iter_mut().find(|p| p.player_id == pid) {
                    if p.hand_size > 0 { p.hand_size -= 1; }
                }
                if self.my_player_id.as_deref() == Some(pid) {
                    let before_len = self.your_hand.len();
                    self.your_hand.retain(|c| c.id != card.id);
                    // #region agent log (removal check)
                    {
                        use std::io::Write;
                        let removed = before_len as i32 - self.your_hand.len() as i32;
                        if removed != 1 {
                            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                                let ids: Vec<String> = self.your_hand.iter().map(|c| format!("{}_{}_{}", c.rank, c.suit, &c.id[..8.min(c.id.len())])).collect();
                                let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"game_tracker.rs:CardPlayed\",\"message\":\"WARN: removal count unexpected\",\"data\":{{\"removed\":{},\"card_id\":\"{}\",\"card_rank\":\"{}\",\"card_suit\":\"{}\",\"hand_after\":{:?}}},\"timestamp\":{},\"hypothesisId\":\"DUPH4\",\"runId\":\"fix3\"}}", removed, card.id, card.rank, card.suit, ids, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                            }
                        }
                    }
                    // #endregion
                }

                self.last_events.push(GameEventDto::CardPlayed {
                    player_id: pid.to_string(),
                    card,
                    declared_suit: suit_str,
                });
            }
            GEvent::CardsDrawn(cd) => {
                let pid = cd.player_id.as_ref().map(|u| u.value.as_str()).unwrap_or("");
                let count = if cd.cards.is_empty() { cd.count } else { cd.cards.len() as u32 };

                if let Some(p) = self.players.iter_mut().find(|p| p.player_id == pid) {
                    p.hand_size += count as usize;
                }
                if self.my_player_id.as_deref() == Some(pid) {
                    let drawn: Vec<CardDto> = cd.cards.iter().map(card_proto_to_dto).collect();
                    let hand_before_ids: Vec<String> = self.your_hand.iter().map(|c| format!("{}_{}", c.rank, c.suit)).collect();
                    self.your_hand.extend(drawn.clone());
                    // #region agent log (dup detection)
                    {
                        use std::io::Write;
                        let ids: Vec<String> = self.your_hand.iter().map(|c| format!("{}_{}", c.rank, c.suit)).collect();
                        let dupes: Vec<String> = {
                            let mut seen = std::collections::HashMap::new();
                            for k in &ids { *seen.entry(k.clone()).or_insert(0u32) += 1; }
                            seen.into_iter().filter(|(_, n)| *n > 1).map(|(k, _)| k).collect()
                        };
                        let drawn_ids: Vec<String> = drawn.iter().map(|c| format!("{}_{}", c.rank, c.suit)).collect();
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                            let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"game_tracker.rs:CardsDrawn\",\"message\":\"draw to my hand\",\"data\":{{\"before\":{:?},\"drawn\":{:?},\"after\":{:?},\"dupes\":{:?},\"raw_card_ids\":{:?}}},\"timestamp\":{},\"hypothesisId\":\"DUPH1H3H4\",\"runId\":\"fix3\"}}", hand_before_ids, drawn_ids, ids, dupes, drawn.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                        }
                    }
                    // #endregion
                    let in_must_cover = self.phase == "mustCoverOwnEight";
                    // In MustCoverOwnEight the engine allows unlimited draws until covered.
                    self.can_draw = in_must_cover;
                    // In MustCoverOwnEight the engine always rejects EndTurn.
                    self.can_end_turn = !in_must_cover;
                    // #region agent log
                    {
                        use std::io::Write;
                        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                            let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"game_tracker.rs:CardsDrawn\",\"message\":\"draw processed\",\"data\":{{\"phase\":\"{}\",\"in_must_cover\":{},\"can_draw\":{},\"can_end_turn\":{},\"count\":{}}},\"timestamp\":{},\"hypothesisId\":\"8CARD\",\"runId\":\"fix3\"}}", self.phase, in_must_cover, self.can_draw, self.can_end_turn, count, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                        }
                    }
                    // #endregion
                    self.last_events.push(GameEventDto::CardsDrawn {
                        player_id: pid.to_string(),
                        cards: Some(drawn),
                        count,
                    });
                } else {
                    self.last_events.push(GameEventDto::CardsDrawn {
                        player_id: pid.to_string(),
                        cards: None,
                        count,
                    });
                }
            }
            GEvent::DeckShuffled(_) => {
                self.last_events.push(GameEventDto::DeckShuffled);
            }
            GEvent::TurnSkipped(ts) => {
                let pid = ts.player_id.as_ref().map(|u| u.value.clone()).unwrap_or_default();
                self.last_events.push(GameEventDto::TurnSkipped { player_id: pid });
            }
            GEvent::SuitDeclared(sd) => {
                let pid = sd.player_id.as_ref().map(|u| u.value.clone()).unwrap_or_default();
                let suit = suit_i32_to_str(sd.suit);
                self.declared_suit = Some(suit.clone());
                self.last_events.push(GameEventDto::SuitDeclared { player_id: pid, suit });
            }
            GEvent::DirectionChanged(dc) => {
                let dir = if dc.clockwise { "clockwise" } else { "counterClockwise" };
                self.last_events.push(GameEventDto::DirectionChanged { new_direction: dir.to_string() });
            }
            GEvent::TurnChanged(tc) => {
                let next = tc.next_player_id.as_ref().map(|u| u.value.clone()).unwrap_or_default();
                self.current_player_id = Some(next.clone());
                self.can_draw = true;
                self.can_end_turn = false;
                // TurnChanged only fires when phase is already Normal (CardPlayed handles
                // the phase transition out of MustCoverOwnEight before TurnChanged is emitted).
                // Ensure we're in normal phase for the incoming player.
                if self.phase == "mustCoverOwnEight" {
                    self.phase = "normal".to_string();
                }
                // #region agent log
                {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("/Users/stevex/src/@he3/101/.cursor/debug-c318cc.log") {
                        let _ = writeln!(f, "{{\"sessionId\":\"c318cc\",\"location\":\"game_tracker.rs:TurnChanged\",\"message\":\"turn changed\",\"data\":{{\"next\":\"{}\",\"phase_after\":\"{}\"}},\"timestamp\":{},\"hypothesisId\":\"8PHASE\",\"runId\":\"fix3\"}}", next, self.phase, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis());
                    }
                }
                // #endregion
                self.last_events.push(GameEventDto::TurnChanged { next_player_id: next });
            }
            GEvent::RoundFinished(rf) => {
                let winner = rf.winner_id.as_ref().map(|u| u.value.clone()).unwrap_or_default();
                self.phase = "roundFinished".to_string();
                self.round_winner_id = Some(winner.clone());
                self.last_events.push(GameEventDto::RoundFinished {
                    winner_id: winner,
                    round_id: rf.round_id.clone(),
                });
            }
            GEvent::ScoreApplied(sa) => {
                let pid = sa.player_id.as_ref().map(|u| u.value.as_str()).unwrap_or("");
                if let Some(p) = self.players.iter_mut().find(|p| p.player_id == pid) {
                    p.total_score = sa.total;
                }
                self.last_events.push(GameEventDto::ScoreApplied {
                    player_id: pid.to_string(),
                    delta: sa.delta,
                    total: sa.total,
                });
            }
            GEvent::PlayerEliminated(pe) => {
                let pid = pe.player_id.as_ref().map(|u| u.value.as_str()).unwrap_or("");
                if let Some(p) = self.players.iter_mut().find(|p| p.player_id == pid) {
                    p.is_eliminated = true;
                    p.hand_size = 0;
                }
                if self.my_player_id.as_deref() == Some(pid) {
                    self.your_hand.clear();
                }
                self.last_events.push(GameEventDto::PlayerEliminated { player_id: pid.to_string() });
            }
            GEvent::GameFinished(gf) => {
                let winner = gf.winner_id.as_ref().map(|u| u.value.clone()).unwrap_or_default();
                self.phase = "gameFinished".to_string();
                self.game_winner_id = Some(winner.clone());
                self.last_events.push(GameEventDto::GameFinished { winner_id: winner });
            }
        }
    }

    fn to_view_dto(&self) -> Option<LocalGameViewDto> {
        let my_id = self.my_player_id.as_deref()?;
        let current = self.current_player_id.as_deref().unwrap_or(my_id);
        let top_discard = self.discard_stack.last().cloned()?;

        let players: Vec<PlayerViewDto> = self.players.iter().map(|p| PlayerViewDto {
            id: p.player_id.clone(),
            display_name: p.display_name.clone(),
            kind: if p.is_bot { "bot".to_string() } else { "human".to_string() },
            status: if p.is_eliminated { "eliminated".to_string() } else { "active".to_string() },
            hand_size: p.hand_size,
            total_score: p.total_score,
            bot_difficulty: None,
            avatar_url: None,
            ready_for_next_round: p.ready_for_next_round,
        }).collect();

        Some(LocalGameViewDto {
            players,
            current_player_id: current.to_string(),
            your_player_id: my_id.to_string(),
            top_discard,
            declared_suit: self.declared_suit.clone(),
            phase: self.phase.clone(),
            your_hand: self.your_hand.clone(),
            can_end_turn: self.can_end_turn,
            can_draw: self.can_draw,
            round_number: self.round_number,
            last_events: self.last_events.clone(),
            round_winner_id: self.round_winner_id.clone(),
            game_winner_id: self.game_winner_id.clone(),
            discard_stack: self.discard_stack.clone(),
            revealed_hands_at_round_end: self.revealed_hands.clone(),
        })
    }
}

// ── Seat info from RoomSnapshot ───────────────────────────────────────────────

/// Minimal seat data needed to initialise the tracker.
pub struct SeatInfo {
    pub user_id: Option<String>,
    /// The player's internal game-engine UUID (seat index order).
    pub player_uuid: String,
    pub display_name: String,
    pub is_bot: bool,
}

// ── Proto helpers ─────────────────────────────────────────────────────────────

fn card_proto_to_dto(card: &game101_protocol::game101::common::Card) -> CardDto {
    use game101_protocol::game101::common::{Rank, Suit};
    // Rank and suit must match the Angular CardModel / Rust mapper.rs convention:
    // lowercase word-based ranks ("six", "jack", …) and lowercase suit names ("clubs", …).
    let rank = match card.rank {
        r if r == Rank::Six as i32 => "six",
        r if r == Rank::Seven as i32 => "seven",
        r if r == Rank::Eight as i32 => "eight",
        r if r == Rank::Nine as i32 => "nine",
        r if r == Rank::Ten as i32 => "ten",
        r if r == Rank::Jack as i32 => "jack",
        r if r == Rank::Queen as i32 => "queen",
        r if r == Rank::King as i32 => "king",
        r if r == Rank::Ace as i32 => "ace",
        _ => "six",
    };
    let suit = match card.suit {
        s if s == Suit::Clubs as i32 => "clubs",
        s if s == Suit::Diamonds as i32 => "diamonds",
        s if s == Suit::Hearts as i32 => "hearts",
        s if s == Suit::Spades as i32 => "spades",
        _ => "clubs",
    };
    CardDto {
        id: card.id.as_ref().map(|c| c.value.clone()).unwrap_or_default(),
        suit: suit.to_string(),
        rank: rank.to_string(),
    }
}

fn suit_i32_to_str(suit: i32) -> String {
    use game101_protocol::game101::common::Suit;
    match suit {
        s if s == Suit::Clubs as i32 => "clubs",
        s if s == Suit::Diamonds as i32 => "diamonds",
        s if s == Suit::Hearts as i32 => "hearts",
        s if s == Suit::Spades as i32 => "spades",
        _ => "clubs",
    }
    .to_string()
}

fn dummy_card() -> CardDto {
    CardDto { id: String::new(), suit: "Clubs".to_string(), rank: "6".to_string() }
}
