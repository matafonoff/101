mod game;
mod online;

use online::commands::{
    OnlineState,
    auth_guest, connect_online, create_online_room,
    get_friends, join_online_room, leave_online_room, list_public_rooms,
    online_confirm_next_round, online_draw_card, online_end_turn, online_play_card,
    respond_friend_request, resume_online_session, search_users, send_friend_request,
    set_ready_online, start_online_room_game,
    transport_event_to_dto, EVT_TRANSPORT,
};

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use game::commands::{
    confirm_next_round, create_local_game, draw_card, end_turn, keep_active, play_card,
    wait_for_others, SharedRuntime,
};
use game::LocalGameRuntime;
use futures::StreamExt;
use network_interface::NetworkInterfaceConfig;
use tauri::Emitter;

#[tauri::command]
fn ping() -> String {
    "pong".to_string()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let runtime: SharedRuntime = Arc::new(Mutex::new(LocalGameRuntime::new()));
    let runtime_turn_timer = Arc::clone(&runtime);
    let online_state = OnlineState::new();

    // Clone Arcs before online_state is moved into .manage().
    let net_gate = Arc::clone(&online_state.network_gate);
    let net_notify = Arc::clone(&online_state.network_notify);
    let transport_for_events = Arc::clone(&online_state.transport);

    tauri::Builder::default()
        .manage(runtime)
        .manage(online_state)
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    // AFK timer is omitted in `RoundFinished` / `GameFinished` (`turn_status_dto` → None).
                    // Never skip `pump_round_ready`: otherwise bot ready deadlines never fire between rounds.
                    if let Some(dto) = {
                        let Ok(guard) = runtime_turn_timer.lock() else {
                            continue;
                        };
                        guard.turn_status_dto()
                    } {
                        let _ = handle.emit("game101-local-game-turn-status", &dto);
                        if dto.level == "kick" && !dto.bot {
                            let kick_ok = {
                                let Ok(mut guard) = runtime_turn_timer.lock() else {
                                    continue;
                                };
                                guard.try_kick_afk().is_ok()
                            };
                            if !kick_ok {
                                continue;
                            }

                            let view_opt = {
                                let Ok(guard) = runtime_turn_timer.lock() else {
                                    continue;
                                };
                                guard.to_view_dto().ok()
                            };
                            if let Some(view) = view_opt {
                                let _ = handle.emit("game101-local-game-player-action", &view);
                            }
                        }
                    }

                    // Between-round readiness (bots 1–7 s, humans 10 s auto) or advance round.
                    let progressed = {
                        let Ok(mut guard) = runtime_turn_timer.lock() else {
                            continue;
                        };
                        match guard.pump_round_ready() {
                            Ok(v) => v,
                            Err(e) => {
                                log::warn!("pump_round_ready failed: {e}");
                                None
                            }
                        }
                    };
                    if let Some(view) = progressed {
                        let _ = handle.emit("game101-local-game-player-action", &view);
                    } else {
                        let interstitial = {
                            let Ok(guard) = runtime_turn_timer.lock() else {
                                continue;
                            };
                            if guard.phase_is_round_finished() {
                                guard.to_view_dto().ok()
                            } else {
                                None
                            }
                        };
                        if let Some(view) = interstitial {
                            let _ = handle.emit("game101-local-game-player-action", &view);
                        }
                    }
                }
            });

            // Network reachability monitor — polls OS interfaces every 800 ms.
            // Updates the gate used by ZenohTransportAdapter::run_reconnect_loop to
            // pause attempts when no usable interface is present.
            tauri::async_runtime::spawn(async move {
                let mut was_up = true;
                loop {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    let up = network_interface::NetworkInterface::show()
                        .map(|ifaces| ifaces.iter().any(|iface| !iface.internal && !iface.addr.is_empty()))
                        .unwrap_or(false);
                    if up != was_up {
                        net_gate.store(up, Ordering::Release);
                        if up {
                            net_notify.notify_waiters();
                        }
                        was_up = up;
                    }
                }
            });

            // Single long-lived forwarder: transport events → Angular Tauri events.
            // Spawned once here so repeated connect_online calls don't create duplicates.
            let fwd_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut stream = transport_for_events.events();
                while let Some(ev) = stream.next().await {
                    if let Some(dto) = transport_event_to_dto(&ev) {
                        let _ = fwd_handle.emit(EVT_TRANSPORT, dto);
                    }
                }
            });

            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ping,
            // Local game
            create_local_game,
            play_card,
            draw_card,
            end_turn,
            confirm_next_round,
            keep_active,
            wait_for_others,
            // Online
            connect_online,
            auth_guest,
            create_online_room,
            list_public_rooms,
            join_online_room,
            leave_online_room,
            start_online_room_game,
            set_ready_online,
            online_play_card,
            online_draw_card,
            online_end_turn,
            online_confirm_next_round,
            search_users,
            send_friend_request,
            respond_friend_request,
            get_friends,
            resume_online_session,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
