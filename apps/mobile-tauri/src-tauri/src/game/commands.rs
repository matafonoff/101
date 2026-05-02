use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{Emitter, State};

use super::dto::{CreateLocalGameRequest, LocalGameViewDto};
use super::error::CommandError;
use super::runtime::{parse_card_id, parse_optional_suit, LocalGameRuntime};

/// Tauri-managed runtime handle. Wrap once in `lib.rs` via `manage()`.
pub type SharedRuntime = Arc<Mutex<LocalGameRuntime>>;

/// Hard cap on other-player actions executed inside a single `wait_for_others`
/// invocation. Defends against pathological engine states; in practice the
/// engine guarantees forward progress so this is never hit.
const MAX_OTHER_PLAYER_ACTIONS_PER_TICK: u32 = 200;

fn lock(runtime: &SharedRuntime) -> Result<std::sync::MutexGuard<'_, LocalGameRuntime>, String> {
    runtime.lock().map_err(|_| {
        let msg = CommandError::BadInput("runtime mutex poisoned".to_string()).to_string();
        log::error!("runtime lock failed: {msg}");
        msg
    })
}

fn snapshot(runtime: &LocalGameRuntime) -> Result<LocalGameViewDto, String> {
    runtime.to_view_dto().map_err(|e| {
        let msg = e.to_string();
        log::warn!("snapshot failed: {msg}");
        msg
    })
}

fn report(scope: &'static str, err: CommandError) -> String {
    let msg = err.to_string();
    log::warn!("{scope} failed: {msg}");
    msg
}

#[tauri::command]
pub fn create_local_game(
    runtime: State<'_, SharedRuntime>,
    request: CreateLocalGameRequest,
) -> Result<LocalGameViewDto, String> {
    log::info!(
        "create_local_game: bots={} stake_tier={:?} explicit_difficulties={}",
        request.bot_count,
        request.stake_tier,
        request.bot_difficulties.is_some(),
    );
    let mut rt = lock(&runtime)?;
    rt.create(request).map_err(|e| report("create_local_game", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn play_card(
    runtime: State<'_, SharedRuntime>,
    card_id: String,
    declared_suit: Option<String>,
) -> Result<LocalGameViewDto, String> {
    log::info!("play_card: card_id={} declared_suit={:?}", card_id, declared_suit);
    let mut rt = lock(&runtime)?;
    let cid = parse_card_id(&card_id).map_err(|e| report("play_card.parse_card_id", e))?;
    let suit = parse_optional_suit(declared_suit.as_deref())
        .map_err(|e| report("play_card.parse_declared_suit", e))?;
    rt.play_card(cid, suit).map_err(|e| report("play_card", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn draw_card(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("draw_card");
    let mut rt = lock(&runtime)?;
    rt.draw_card().map_err(|e| report("draw_card", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn end_turn(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("end_turn");
    let mut rt = lock(&runtime)?;
    rt.end_turn().map_err(|e| report("end_turn", e))?;
    snapshot(&rt)
}

/// Human pressed «Ready» between rounds. Eliminated seats do not confirm.
/// The next round starts once every **active** seat has acknowledged (bots
/// auto-confirm after 1–7 s; idle humans after 10 s). Rejects if the human
/// is eliminated.
#[tauri::command]
pub fn confirm_next_round(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("confirm_next_round");
    let mut rt = lock(&runtime)?;
    rt.human_confirm_next_round()
        .map_err(|e| report("confirm_next_round", e))
}

#[tauri::command]
pub fn keep_active(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("keep_active");
    let mut rt = lock(&runtime)?;
    rt.keep_active().map_err(|e| report("keep_active", e))?;
    snapshot(&rt)
}

/// Drive all non-human players until it is the human's turn (or the
/// round/game ends). Each step applies human-like thinking + action delays
/// with `tokio::time::sleep` and emits a snapshot event so the UI can
/// update incrementally without waiting for the whole sequence.
///
/// Returns the final view DTO after all actions are resolved.
#[tauri::command]
pub async fn wait_for_others(
    runtime: State<'_, SharedRuntime>,
    app: tauri::AppHandle,
) -> Result<LocalGameViewDto, String> {
    let mut steps = 0u32;
    loop {
        if steps >= MAX_OTHER_PLAYER_ACTIONS_PER_TICK {
            log::warn!(
                "wait_for_others: hit limit of {MAX_OTHER_PLAYER_ACTIONS_PER_TICK} actions"
            );
            break;
        }

        // Peek: releases the lock so the UI can still respond while sleeping.
        let pending = {
            let mut guard = lock(&runtime)?;
            guard
                .peek_next_other_player_action()
                .map_err(|e| report("wait_for_others.peek", e))?
        };

        let Some(p) = pending else { break };
        let thinking_ms = p.thinking_ms;
        let action_ms = p.action_ms;

        // Thinking pause (before the move is "revealed").
        if thinking_ms > 0 {
            tokio::time::sleep(Duration::from_millis(thinking_ms)).await;
        }

        // Execute: acquire lock again to apply the command (pass the same
        // `PendingPlayerAction` obtained above — it is not cached on the runtime).
        let dto = {
            let mut guard = lock(&runtime)?;
            guard
                .execute_pending_action(p)
                .map_err(|e| report("wait_for_others.execute", e))?
        };

        // Push incremental update to the frontend.
        let _ = app.emit("game101-local-game-player-action", &dto);

        // Action pose pause (after the move is shown).
        if action_ms > 0 {
            tokio::time::sleep(Duration::from_millis(action_ms)).await;
        }

        steps += 1;
    }

    // Return the final snapshot.
    let guard = lock(&runtime)?;
    snapshot(&guard)
}
