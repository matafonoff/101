use game101_core::{GameCommand, GameEvent, Rules};

use crate::error::BotError;
use crate::memory::BotMemory;
use crate::view::BotPlayerView;

/// A bot that decides its next command from a public view + external memory.
///
/// Strategies are pure decision functions. The trait is `&self` (no interior
/// mutation), and `Send + Sync` so a `Box<dyn BotStrategy>` can be shipped
/// across threads or held by a long-lived service.
///
/// Memory is owned by the caller and threaded explicitly; this keeps each
/// bot a stateless policy and lets higher layers (e.g. the host engine) save,
/// restore, or reset memory independently of strategy lifetime.
pub trait BotStrategy: Send + Sync {
    /// Pick the next command for `view.player_id`.
    ///
    /// `rng` is threaded in so strategies and any wrapper layers (e.g.
    /// `MistakeWrapper`) share a single deterministic source of randomness
    /// owned by the runtime. Implementations that are deterministic may
    /// ignore `rng` (pass through to the wrapper).
    fn choose_command(
        &self,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        rules: &Rules,
        rng: &mut dyn rand::RngCore,
    ) -> Result<GameCommand, BotError>;

    /// Update memory in response to an observed engine event.
    ///
    /// The default forwards to [`BotMemory::observe`]. Strategies can
    /// override to add per-tier logic (e.g. extra invariants or richer
    /// signals not captured by the default policy).
    fn observe(
        &self,
        event: &GameEvent,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        _rules: &Rules,
    ) {
        memory.observe(event, view);
    }
}
