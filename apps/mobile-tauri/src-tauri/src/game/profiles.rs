//! Bot identity pool and human profile management.
//!
//! Every participant in a local game (human or bot) is represented by a
//! `UserProfile`. Bots are drawn from a pre-seeded name pool so successive
//! games feature different named opponents.

use game101_bots::BotDifficulty;
use game101_core::PlayerId;
use rand::seq::SliceRandom;
use rand::rngs::StdRng;

#[derive(Clone, Debug)]
pub struct UserProfile {
    pub user_id: PlayerId,
    pub display_name: String,
    /// `None` → frontend renders initials avatar; `Some(url)` → `<img>`.
    pub avatar_url: Option<String>,
    pub kind: ProfileKind,
}

#[derive(Clone, Debug)]
pub enum ProfileKind {
    Human,
    Bot { difficulty: BotDifficulty },
}

static BOT_NAMES_DUMMY: &[&str] = &[
    "Brick", "Dusty", "Glitch", "Rustle", "Stumble", "Bonk", "Clunk", "Fumble",
];
static BOT_NAMES_INTERMEDIATE: &[&str] = &[
    "Sparrow", "Polar", "Mocha", "Vinyl", "Shade", "Clover", "Ember", "Cobalt",
];
static BOT_NAMES_PRO: &[&str] = &[
    "Echo", "Nova", "Cipher", "Flint", "Prism", "Axon", "Zenith", "Pulse",
];

/// Pre-create a pool of named bot profiles (one per name, unique IDs).
/// The pool is kept in `LocalGameRuntime` and re-used across games within
/// the same app session so the same bot "identity" can return.
pub fn build_bot_pool() -> Vec<UserProfile> {
    let mut pool = Vec::new();
    for &name in BOT_NAMES_DUMMY {
        pool.push(UserProfile {
            user_id: PlayerId::new(),
            display_name: name.to_string(),
            avatar_url: None,
            kind: ProfileKind::Bot { difficulty: BotDifficulty::Dummy },
        });
    }
    for &name in BOT_NAMES_INTERMEDIATE {
        pool.push(UserProfile {
            user_id: PlayerId::new(),
            display_name: name.to_string(),
            avatar_url: None,
            kind: ProfileKind::Bot { difficulty: BotDifficulty::Intermediate },
        });
    }
    for &name in BOT_NAMES_PRO {
        pool.push(UserProfile {
            user_id: PlayerId::new(),
            display_name: name.to_string(),
            avatar_url: None,
            kind: ProfileKind::Bot { difficulty: BotDifficulty::Pro },
        });
    }
    pool
}

/// Pick `difficulties.len()` profiles from `pool`, matching each requested
/// difficulty. Profiles are chosen without replacement so different bots
/// get distinct names even when the same difficulty is requested twice.
///
/// Falls back to any unused bot profile when the exact difficulty is
/// exhausted, and generates a synthetic name as a last resort.
pub fn pick_bot_profiles(
    rng: &mut StdRng,
    pool: &[UserProfile],
    difficulties: &[BotDifficulty],
) -> Vec<UserProfile> {
    let mut used: Vec<bool> = vec![false; pool.len()];
    let mut result = Vec::with_capacity(difficulties.len());

    for diff in difficulties {
        // Prefer matching difficulty.
        let matching: Vec<usize> = pool
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                !used[*i] && matches!(&p.kind, ProfileKind::Bot { difficulty } if difficulty == diff)
            })
            .map(|(i, _)| i)
            .collect();

        let chosen_idx = if let Some(&idx) = matching.choose(rng) {
            idx
        } else {
            // Fallback: any unused bot.
            let any: Vec<usize> = pool
                .iter()
                .enumerate()
                .filter(|(i, p)| !used[*i] && matches!(&p.kind, ProfileKind::Bot { .. }))
                .map(|(i, _)| i)
                .collect();
            if let Some(&idx) = any.choose(rng) {
                idx
            } else {
                // Last resort: synthesise.
                result.push(UserProfile {
                    user_id: PlayerId::new(),
                    display_name: format!("Bot{}", result.len() + 1),
                    avatar_url: None,
                    kind: ProfileKind::Bot { difficulty: *diff },
                });
                continue;
            }
        };

        used[chosen_idx] = true;
        result.push(pool[chosen_idx].clone());
    }

    result
}
