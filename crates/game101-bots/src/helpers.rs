use game101_core::{
    Card, Direction, PlayerId, PlayerStatus, Rank, Rules, Suit, can_cover, card_score,
};

use crate::memory::BotMemory;
use crate::view::BotPlayerView;

/// Indices into `view.hand` of every card the bot may legally play right now.
///
/// Uses the engine's own `can_cover` so the helper stays in lock-step with
/// the truth of legality across every phase, including `MustCoverOwnEight`
/// (where any card that covers the eight is acceptable, not just a non-eight).
pub fn find_playable_cards(view: &BotPlayerView, rules: &Rules) -> Vec<usize> {
    view.hand
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            if can_cover(c, &view.top_discard, view.declared_suit, rules) {
                Some(i)
            } else {
                None
            }
        })
        .collect()
}

/// Pick a declared suit when a queen is played, ignoring opponent context.
///
/// Strategy: choose the suit the bot holds most of (excluding queens, which
/// are wildcards) so future turns benefit from suit continuity. Ties break
/// by `Suit` enum order. An empty / queen-only hand falls back to `Clubs`.
pub fn choose_declared_suit(hand: &[Card]) -> Suit {
    let mut counts = [0i32; 4];
    for c in hand.iter().filter(|c| c.rank != Rank::Queen) {
        counts[suit_index(c.suit)] += 1;
    }
    if counts.iter().all(|&n| n == 0) {
        return Suit::Clubs;
    }
    let mut best_idx = 0;
    let mut best_count = counts[0];
    for (i, &n) in counts.iter().enumerate().skip(1) {
        if n > best_count {
            best_count = n;
            best_idx = i;
        }
    }
    suit_from_index(best_idx)
}

/// Smart queen-suit picker used by Intermediate and Pro.
///
/// Layered preferences:
/// 1. If the next opponent is known to dislike a suit, declare that suit.
/// 2. If `pro_mode` and K-spades is still live and the previous opponent
///    isn't recorded as suit-out on Spades, exclude Spades.
/// 3. Score remaining suits by `(suit == majority_in_hand) * 4 + discarded_count_in_suit(s)`
///    (Pro) or pure majority (Intermediate). Ties break by `Suit` enum order.
pub(crate) fn choose_declared_suit_smart(
    view: &BotPlayerView,
    memory: &BotMemory,
    pro_mode: bool,
) -> Suit {
    if let Some(next) = view.next_player_id() {
        for &s in ALL_SUITS.iter() {
            if memory.opponent_dislikes_suit(next, s) {
                if pro_mode && exclude_spades_for_caution(view, memory) && s == Suit::Spades {
                    continue;
                }
                return s;
            }
        }
    }

    let majority = choose_declared_suit(&view.hand);
    let exclude_spades = pro_mode && exclude_spades_for_caution(view, memory);

    let mut best = majority;
    let mut best_score = i32::MIN;
    for &s in ALL_SUITS.iter() {
        if exclude_spades && s == Suit::Spades {
            continue;
        }
        let majority_bonus = if s == majority { 4 } else { 0 };
        let depletion_bonus = if pro_mode {
            memory.discarded_count_in_suit(s) as i32
        } else {
            0
        };
        let score = majority_bonus + depletion_bonus;
        if score > best_score {
            best_score = score;
            best = s;
        }
    }
    best
}

/// "Tactical desire to play this card right now."
///
/// Higher scores mean *more attractive* to dump immediately:
/// `card_score(c)` (high-value cards we want off our hand) plus a bonus for
/// special cards that punish opponents (6/7/Ace get +3, King of Spades +10).
/// Used as the base term for both Intermediate and Pro decision functions.
pub fn card_tactical_weight(card: &Card) -> i32 {
    let mut weight = card_score(card);
    match card.rank {
        Rank::Six | Rank::Seven | Rank::Ace => weight += 3,
        Rank::King if card.suit == Suit::Spades => weight += 10,
        _ => {}
    }
    weight
}

/// True iff K-spades is neither in the bot's hand nor on the discard pile —
/// i.e. it could still be in an opponent's hand or in the deck. Used by Pro
/// to reason about Spade risk.
pub fn king_of_spades_live(view: &BotPlayerView) -> bool {
    let in_hand = view
        .hand
        .iter()
        .any(|c| c.rank == Rank::King && c.suit == Suit::Spades);
    if in_hand {
        return false;
    }
    let in_discard = view
        .discard_pile
        .iter()
        .any(|c| c.rank == Rank::King && c.suit == Suit::Spades);
    !in_discard
}

// ---------------------------------------------------------------------------
// Internal scoring (shared by Intermediate and Pro)
// ---------------------------------------------------------------------------

/// Composite scoring used by Intermediate (`pro_mode = false`) and Pro
/// (`pro_mode = true`). See plan for the layered heuristics:
/// score-min, queen-save, multi-player penalty bonus, dislike-aware,
/// weak-opponent target, K-spades caution, reverse-direction defence.
pub(crate) fn score_smart(
    card: &Card,
    view: &BotPlayerView,
    memory: &BotMemory,
    rules: &Rules,
    pro_mode: bool,
) -> i32 {
    let mut score = card_tactical_weight(card);
    let hand_len = view.hand.len();
    let active_count = view.active_players_count();
    let next = view.next_player_id();
    let prev = view.previous_player_id();
    let is_penalty_or_ace = matches!(card.rank, Rank::Six | Rank::Seven | Rank::Ace)
        || (card.rank == Rank::King && card.suit == Suit::Spades);

    if card.rank == Rank::Queen && hand_len > 1 {
        score -= 100;
    }

    if active_count > 2 && is_penalty_or_ace {
        score += 5;
    }

    if let Some(next_id) = next
        && memory.opponent_dislikes_suit(next_id, card.suit)
    {
        score += 8;
    }

    if pro_mode {
        if let Some(next_id) = next
            && is_penalty_or_ace
            && is_weakest_opponent(view, next_id)
        {
            score += 12;
        }

        let is_special = is_penalty_or_ace
            || card.rank == Rank::Eight
            || card.rank == Rank::Queen
            || (card.rank == Rank::Ten && rules.ten_reverses_direction);
        if !is_special && card.suit == Suit::Spades && king_of_spades_live(view) {
            let prev_dislikes_spades =
                prev.is_some_and(|pid| memory.opponent_dislikes_suit(pid, Suit::Spades));
            if !prev_dislikes_spades {
                score -= 15;
            }
        }

        if card.rank == Rank::Ten
            && rules.ten_reverses_direction
            && reverse_flips_to_weaker_target(view)
        {
            score += 10;
        }
    }

    score
}

// ---------------------------------------------------------------------------
// Pro-mode primitives
// ---------------------------------------------------------------------------

const ALL_SUITS: [Suit; 4] = [Suit::Clubs, Suit::Diamonds, Suit::Hearts, Suit::Spades];

fn suit_index(suit: Suit) -> usize {
    match suit {
        Suit::Clubs => 0,
        Suit::Diamonds => 1,
        Suit::Hearts => 2,
        Suit::Spades => 3,
    }
}

fn suit_from_index(idx: usize) -> Suit {
    ALL_SUITS[idx]
}

fn exclude_spades_for_caution(view: &BotPlayerView, memory: &BotMemory) -> bool {
    if !king_of_spades_live(view) {
        return false;
    }
    let prev = match view.previous_player_id() {
        Some(p) => p,
        None => return false,
    };
    !memory.opponent_dislikes_suit(prev, Suit::Spades)
}

/// True iff `target` has the strict minimum hand size among *active*
/// opponents (excluding the bot itself). If everyone ties, returns false.
fn is_weakest_opponent(view: &BotPlayerView, target: PlayerId) -> bool {
    let me = view.player_id;
    let target_size = match view
        .opponent(target)
        .filter(|p| p.status == PlayerStatus::Active)
    {
        Some(p) => p.hand_size,
        None => return false,
    };
    let mut min = usize::MAX;
    let mut max = 0usize;
    for p in view.players.iter() {
        if p.id == me || p.status != PlayerStatus::Active {
            continue;
        }
        min = min.min(p.hand_size);
        max = max.max(p.hand_size);
    }
    if min == max {
        return false;
    }
    target_size == min
}

/// True iff reversing direction would change the next opponent from the
/// strict largest-hand opponent to the strict smallest-hand opponent.
fn reverse_flips_to_weaker_target(view: &BotPlayerView) -> bool {
    let me = view.player_id;
    let mut min = usize::MAX;
    let mut max = 0usize;
    for p in view.players.iter() {
        if p.id == me || p.status != PlayerStatus::Active {
            continue;
        }
        min = min.min(p.hand_size);
        max = max.max(p.hand_size);
    }
    if min == max {
        return false;
    }

    let next_curr = match view.next_player_id() {
        Some(id) => id,
        None => return false,
    };
    let curr_size = view.opponent(next_curr).map(|p| p.hand_size).unwrap_or(usize::MAX);

    // Walk the reverse direction explicitly via a temporary view.
    let mut reversed = view.clone();
    reversed.direction = match view.direction {
        Direction::Clockwise => Direction::CounterClockwise,
        Direction::CounterClockwise => Direction::Clockwise,
    };
    let next_rev = match reversed.next_player_id() {
        Some(id) => id,
        None => return false,
    };
    let rev_size = view.opponent(next_rev).map(|p| p.hand_size).unwrap_or(usize::MAX);

    curr_size == max && rev_size == min
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{CardId, TurnPhase};
    use uuid::Uuid;

    use crate::memory::{BotMemory, MemoryPolicy, OpponentDislike};
    use crate::view::PublicPlayer;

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

    fn view_with(
        my_id: PlayerId,
        hand: Vec<Card>,
        top: Card,
        players: Vec<PublicPlayer>,
    ) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand,
            players,
            direction: Direction::Clockwise,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: my_id,
            drawn_cards_this_turn: 0,
        }
    }

    // -----------------------------------------------------------------------
    // find_playable_cards
    // -----------------------------------------------------------------------

    #[test]
    fn find_playable_cards_matches_suit_or_rank() {
        let top = card(Suit::Hearts, Rank::Nine);
        let h1 = card(Suit::Hearts, Rank::Six); // matches by suit
        let h2 = card(Suit::Spades, Rank::Nine); // matches by rank
        let h3 = card(Suit::Diamonds, Rank::Seven); // no match
        let view = view_with(pid(1), vec![h1, h2, h3], top, vec![pub_player(pid(1), 3)]);
        let playable = find_playable_cards(&view, &Rules::default());
        assert_eq!(playable, vec![0, 1]);
    }

    #[test]
    fn find_playable_cards_queen_is_always_playable() {
        let top = card(Suit::Hearts, Rank::Nine);
        let q = card(Suit::Spades, Rank::Queen);
        let bad = card(Suit::Diamonds, Rank::Six);
        let view = view_with(pid(1), vec![bad, q], top, vec![pub_player(pid(1), 2)]);
        let playable = find_playable_cards(&view, &Rules::default());
        assert_eq!(playable, vec![1]);
    }

    #[test]
    fn find_playable_cards_respects_declared_suit() {
        let top = card(Suit::Hearts, Rank::Nine);
        let h_clubs = card(Suit::Clubs, Rank::Six);
        let h_hearts = card(Suit::Hearts, Rank::Six);
        let mut view = view_with(
            pid(1),
            vec![h_hearts, h_clubs],
            top,
            vec![pub_player(pid(1), 2)],
        );
        view.declared_suit = Some(Suit::Clubs);
        let playable = find_playable_cards(&view, &Rules::default());
        assert_eq!(playable, vec![1]);
    }

    // -----------------------------------------------------------------------
    // choose_declared_suit
    // -----------------------------------------------------------------------

    #[test]
    fn choose_declared_suit_majority() {
        let hand = vec![
            card(Suit::Hearts, Rank::Six),
            card(Suit::Hearts, Rank::Seven),
            card(Suit::Spades, Rank::Six),
        ];
        assert_eq!(choose_declared_suit(&hand), Suit::Hearts);
    }

    #[test]
    fn choose_declared_suit_tie_break_by_suit_order() {
        let hand = vec![
            card(Suit::Hearts, Rank::Six),
            card(Suit::Spades, Rank::Six),
        ];
        // Tie: both suits have count 1. First in ALL_SUITS order wins among equals.
        // Hearts (idx 2) vs Spades (idx 3) -> Hearts (because we keep first seen
        // when later equals it — `n > best_count`, not `>=`).
        assert_eq!(choose_declared_suit(&hand), Suit::Hearts);
    }

    #[test]
    fn choose_declared_suit_excludes_queens() {
        let hand = vec![
            card(Suit::Hearts, Rank::Queen),
            card(Suit::Hearts, Rank::Queen),
            card(Suit::Clubs, Rank::Six),
        ];
        // Both queens would skew toward Hearts; but excluding queens, Clubs wins.
        assert_eq!(choose_declared_suit(&hand), Suit::Clubs);
    }

    #[test]
    fn choose_declared_suit_empty_hand_clubs() {
        assert_eq!(choose_declared_suit(&[]), Suit::Clubs);
    }

    #[test]
    fn choose_declared_suit_only_queens_clubs() {
        let hand = vec![card(Suit::Hearts, Rank::Queen)];
        assert_eq!(choose_declared_suit(&hand), Suit::Clubs);
    }

    // -----------------------------------------------------------------------
    // card_tactical_weight
    // -----------------------------------------------------------------------

    #[test]
    fn card_tactical_weight_orders_specials_above_basics() {
        // Six: 6 + 3 = 9; Seven: 7 + 3 = 10; Ace: 11 + 3 = 14.
        assert_eq!(card_tactical_weight(&card(Suit::Hearts, Rank::Six)), 9);
        assert_eq!(card_tactical_weight(&card(Suit::Hearts, Rank::Seven)), 10);
        assert_eq!(card_tactical_weight(&card(Suit::Hearts, Rank::Ace)), 14);
        // King of Spades: 4 + 10 = 14; non-spades king: 4.
        assert_eq!(card_tactical_weight(&card(Suit::Spades, Rank::King)), 14);
        assert_eq!(card_tactical_weight(&card(Suit::Hearts, Rank::King)), 4);
        // Nine: 0 (no bonus).
        assert_eq!(card_tactical_weight(&card(Suit::Hearts, Rank::Nine)), 0);
    }

    // -----------------------------------------------------------------------
    // king_of_spades_live
    // -----------------------------------------------------------------------

    #[test]
    fn king_of_spades_live_true_when_neither_in_hand_nor_discard() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = view_with(pid(1), vec![card(Suit::Clubs, Rank::Six)], top, vec![pub_player(pid(1), 1)]);
        assert!(king_of_spades_live(&view));
    }

    #[test]
    fn king_of_spades_live_false_when_in_hand() {
        let top = card(Suit::Hearts, Rank::Nine);
        let ks = card(Suit::Spades, Rank::King);
        let view = view_with(pid(1), vec![ks], top, vec![pub_player(pid(1), 1)]);
        assert!(!king_of_spades_live(&view));
    }

    #[test]
    fn king_of_spades_live_false_when_in_discard() {
        let ks = card(Suit::Spades, Rank::King);
        let view = view_with(pid(1), vec![card(Suit::Clubs, Rank::Six)], ks, vec![pub_player(pid(1), 1)]);
        assert!(!king_of_spades_live(&view));
    }

    // -----------------------------------------------------------------------
    // is_weakest_opponent / reverse_flips_to_weaker_target (private)
    // -----------------------------------------------------------------------

    #[test]
    fn is_weakest_opponent_strict_minimum() {
        let top = card(Suit::Hearts, Rank::Nine);
        let players = vec![
            pub_player(pid(1), 4),
            pub_player(pid(2), 1),
            pub_player(pid(3), 6),
        ];
        let view = view_with(pid(1), Vec::new(), top, players);
        assert!(is_weakest_opponent(&view, pid(2)));
        assert!(!is_weakest_opponent(&view, pid(3)));
    }

    #[test]
    fn is_weakest_opponent_false_when_tied() {
        let top = card(Suit::Hearts, Rank::Nine);
        let players = vec![
            pub_player(pid(1), 3),
            pub_player(pid(2), 3),
            pub_player(pid(3), 3),
        ];
        let view = view_with(pid(1), Vec::new(), top, players);
        assert!(!is_weakest_opponent(&view, pid(2)));
    }

    #[test]
    fn reverse_flips_to_weaker_target_basic() {
        let top = card(Suit::Hearts, Rank::Nine);
        // P1 (me) -> next CW is P2 (size 7, max), reverse next is P3 (size 1, min).
        let players = vec![
            pub_player(pid(1), 3),
            pub_player(pid(2), 7),
            pub_player(pid(3), 1),
        ];
        let view = view_with(pid(1), Vec::new(), top, players);
        assert!(reverse_flips_to_weaker_target(&view));
    }

    #[test]
    fn reverse_flips_to_weaker_target_false_when_no_change() {
        let top = card(Suit::Hearts, Rank::Nine);
        let players = vec![
            pub_player(pid(1), 3),
            pub_player(pid(2), 1),
            pub_player(pid(3), 7),
        ];
        let view = view_with(pid(1), Vec::new(), top, players);
        // CW next is P2 (min). Reversing makes next P3 (max). Not the right direction.
        assert!(!reverse_flips_to_weaker_target(&view));
    }

    // -----------------------------------------------------------------------
    // choose_declared_suit_smart (Pro / Intermediate)
    // -----------------------------------------------------------------------

    #[test]
    fn choose_declared_suit_smart_prefers_known_dislike() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = view_with(
            pid(1),
            vec![card(Suit::Clubs, Rank::Six), card(Suit::Clubs, Rank::Seven)],
            top,
            vec![pub_player(pid(1), 2), pub_player(pid(2), 4)],
        );

        let mut mem = BotMemory::new(MemoryPolicy::intermediate());
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Hearts,
            remaining_turns: Some(2),
        });
        assert_eq!(choose_declared_suit_smart(&view, &mem, false), Suit::Hearts);
    }

    #[test]
    fn choose_declared_suit_smart_falls_back_to_majority() {
        let top = card(Suit::Hearts, Rank::Nine);
        let view = view_with(
            pid(1),
            vec![
                card(Suit::Clubs, Rank::Six),
                card(Suit::Clubs, Rank::Seven),
                card(Suit::Spades, Rank::Six),
            ],
            top,
            vec![pub_player(pid(1), 3), pub_player(pid(2), 4)],
        );
        let mem = BotMemory::new(MemoryPolicy::intermediate());
        assert_eq!(choose_declared_suit_smart(&view, &mem, false), Suit::Clubs);
    }
}
