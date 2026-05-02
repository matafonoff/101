/// Protocol-level handlers: translate proto request types → service calls → proto response types.
///
/// These functions are wired to zenoh message dispatch in stage 11 (gateway layer).
/// They are free of transport concerns and can be unit-tested independently.

use game101_protocol::game101::user as proto_user;
use game101_protocol::game101::friend as proto_friend;
use game101_protocol::game101::error::{ErrorCode, ErrorResponse};

use crate::errors::{AuthError, FriendError, UserError};
use crate::services::{AuthService, FriendService, UserService};
use crate::storage::{UserRecord, UserId};

// ── Helpers ───────────────────────────────────────────────────────────────────

fn user_record_to_proto(u: &UserRecord) -> proto_user::UserProfile {
    proto_user::UserProfile {
        id: Some(game101_protocol::game101::common::UserId { value: u.id.clone() }),
        username: u.username.clone(),
        display_name: u.display_name.clone(),
        kind: if u.is_bot {
            proto_user::UserKind::Bot as i32
        } else {
            proto_user::UserKind::Human as i32
        },
        avatar_item_id: u.avatar_item_id.clone(),
    }
}

fn error_response(code: ErrorCode, message: impl Into<String>) -> ErrorResponse {
    ErrorResponse { code: code as i32, message: message.into(), retryable: false }
}

// ── Auth ──────────────────────────────────────────────────────────────────────

pub enum AuthResult {
    Ok(proto_user::AuthResponse),
    Err(ErrorResponse),
}

pub async fn handle_auth(
    svc: &AuthService,
    req: proto_user::AuthRequest,
) -> AuthResult {
    match svc
        .auth_guest(
            &req.device_id,
            req.preferred_username.as_deref(),
            req.display_name.as_deref(),
        )
        .await
    {
        Ok((user, session_id)) => AuthResult::Ok(proto_user::AuthResponse {
            session_id: session_id.0,
            profile: Some(user_record_to_proto(&user)),
        }),
        Err(AuthError::EmptyDeviceId) => AuthResult::Err(error_response(
            ErrorCode::Unspecified,
            "device_id must not be empty",
        )),
        Err(e) => AuthResult::Err(error_response(
            ErrorCode::Internal,
            e.to_string(),
        )),
    }
}

// ── User search ───────────────────────────────────────────────────────────────

pub enum SearchResult {
    Ok(proto_user::SearchUsersResponse),
    Err(ErrorResponse),
}

pub async fn handle_search_users(
    svc: &UserService,
    req: proto_user::SearchUsersRequest,
) -> SearchResult {
    match svc.search(&req.query, req.limit).await {
        Ok(users) => SearchResult::Ok(proto_user::SearchUsersResponse {
            users: users.iter().map(user_record_to_proto).collect(),
        }),
        Err(UserError::QueryTooShort) => SearchResult::Err(error_response(
            ErrorCode::Unspecified,
            "search query must be at least 2 characters",
        )),
        Err(e) => SearchResult::Err(error_response(ErrorCode::Internal, e.to_string())),
    }
}

// ── Friends ───────────────────────────────────────────────────────────────────

pub enum FriendResult {
    Ok(proto_friend::FriendListResponse),
    Err(ErrorResponse),
}

pub async fn handle_send_friend_request(
    svc: &FriendService,
    requester_id: &UserId,
    req: proto_friend::SendFriendRequest,
) -> FriendResult {
    let target_id = match req.target_user_id {
        None => return FriendResult::Err(error_response(ErrorCode::Unspecified, "missing target_user_id")),
        Some(uid) => UserId(uid.value),
    };

    match svc.send_request(requester_id, &target_id).await {
        Ok(_) => friend_list_response(svc, requester_id).await,
        Err(FriendError::CannotFriendSelf) => FriendResult::Err(error_response(
            ErrorCode::Forbidden,
            "cannot send friend request to yourself",
        )),
        Err(FriendError::Duplicate) => {
            // Idempotent: return current state as if it succeeded
            friend_list_response(svc, requester_id).await
        }
        Err(e) => FriendResult::Err(error_response(ErrorCode::Internal, e.to_string())),
    }
}

pub async fn handle_respond_friend_request(
    svc: &FriendService,
    responder_id: &UserId,
    req: proto_friend::RespondFriendRequest,
) -> FriendResult {
    let requester_id = match req.requester_user_id {
        None => return FriendResult::Err(error_response(ErrorCode::Unspecified, "missing requester_user_id")),
        Some(uid) => UserId(uid.value),
    };

    let accept = match proto_friend::FriendResponse::try_from(req.response) {
        Ok(proto_friend::FriendResponse::Accept) => true,
        Ok(proto_friend::FriendResponse::Reject) => false,
        _ => return FriendResult::Err(error_response(ErrorCode::Unspecified, "unknown response value")),
    };

    match svc.respond_request(&requester_id, responder_id, accept).await {
        Ok(_) => friend_list_response(svc, responder_id).await,
        Err(FriendError::NotFound) => FriendResult::Err(error_response(
            ErrorCode::NotFound,
            "no pending request from that user",
        )),
        Err(e) => FriendResult::Err(error_response(ErrorCode::Internal, e.to_string())),
    }
}

pub async fn handle_get_friends(
    svc: &FriendService,
    user_id: &UserId,
    _req: proto_friend::GetFriendsRequest,
) -> FriendResult {
    friend_list_response(svc, user_id).await
}

// ── shared helper ─────────────────────────────────────────────────────────────

// ── Room / Lobby (stage 08) ────────────────────────────────────────────────────

use game101_protocol::game101::room as proto_room;
use crate::room::{ActiveRoomLobbyState, RoomError};
use crate::services::{CreateRoomSettings, RoomService};
use crate::storage::{RoomId, RoomRecord, RoomVisibility};

pub enum RoomResult<T> {
    Ok(T),
    Err(ErrorResponse),
}

fn room_error_response(e: &RoomError) -> ErrorResponse {
    let code = match e {
        RoomError::NotFound(_) => ErrorCode::NotFound,
        RoomError::NotOwner | RoomError::SpectatorCannotPlay => ErrorCode::Forbidden,
        RoomError::InvalidTitle | RoomError::InvalidMaxPlayers |
        RoomError::InvalidPassword | RoomError::InviteRequired |
        RoomError::InvalidInvite | RoomError::Full(_) |
        RoomError::AlreadyJoined | RoomError::NotEnoughPlayers |
        RoomError::WrongPhase | RoomError::NotYourTurn |
        RoomError::SeatChoiceRequired | RoomError::InvalidSeatSelection => ErrorCode::Unspecified,
        _ => ErrorCode::Internal,
    };
    error_response(code, e.to_string())
}

fn room_record_to_proto_snapshot(r: &RoomRecord) -> proto_room::RoomSnapshot {
    let vis = if r.visibility == RoomVisibility::Public {
        proto_room::RoomVisibility::Public
    } else {
        proto_room::RoomVisibility::Private
    };
    proto_room::RoomSnapshot {
        room_id: Some(game101_protocol::game101::common::RoomId { value: r.id.clone() }),
        config: Some(proto_room::RoomConfig {
            visibility: vis as i32,
            max_players: r.max_players as u32,
            password: None,
        }),
        status: proto_room::RoomStatus::Waiting as i32,
        seats: (1..=(r.max_players as u32))
            .map(|seat_index| proto_room::RoomSeat {
                seat_index,
                user_id: None,
                display_name: String::new(),
                is_bot: false,
                is_spectator: false,
                total_score: 0,
                is_eliminated: false,
                is_ready: false,
                player_uuid: None,
            })
            .collect(),
        host_user_id: Some(game101_protocol::game101::common::UserId { value: r.owner_user_id.clone() }),
        active_game_id: None,
        revision: Some(game101_protocol::game101::common::Revision { value: 0 }),
        ready_check_deadline_ms: None,
    }
}

fn lobby_to_proto_snapshot(lobby: &ActiveRoomLobbyState) -> proto_room::RoomSnapshot {
    let revision = lobby.revision;
    let seats = lobby
        .seats
        .iter()
        .enumerate()
        .map(|(idx, seat)| {
            let seat_index = (idx + 1) as u32;
            if let Some(user_id) = seat {
                let display_name = lobby
                    .display_names
                    .get(&user_id.0)
                    .cloned()
                    .unwrap_or_else(|| user_id.0.clone());
                proto_room::RoomSeat {
                    seat_index,
                    user_id: Some(game101_protocol::game101::common::UserId { value: user_id.0.clone() }),
                    display_name,
                    is_bot: false,
                    is_spectator: false,
                    total_score: 0,
                    is_eliminated: false,
                    is_ready: false,
                    player_uuid: None,
                }
            } else {
                proto_room::RoomSeat {
                    seat_index,
                    user_id: None,
                    display_name: String::new(),
                    is_bot: false,
                    is_spectator: false,
                    total_score: 0,
                    is_eliminated: false,
                    is_ready: false,
                    player_uuid: None,
                }
            }
        })
        .collect();
    proto_room::RoomSnapshot {
        room_id: Some(game101_protocol::game101::common::RoomId { value: lobby.room_id.0.clone() }),
        config: Some(proto_room::RoomConfig {
            visibility: proto_room::RoomVisibility::Public as i32,
            max_players: lobby.max_players as u32,
            password: None,
        }),
        status: proto_room::RoomStatus::Waiting as i32,
        seats,
        host_user_id: Some(game101_protocol::game101::common::UserId { value: lobby.owner_id.0.clone() }),
        active_game_id: None,
        revision: Some(game101_protocol::game101::common::Revision { value: revision }),
        ready_check_deadline_ms: None,
    }
}

pub async fn handle_create_room(
    svc: &RoomService,
    owner_id: &UserId,
    owner_display_name: String,
    req: proto_room::CreateRoomRequest,
) -> RoomResult<proto_room::CreateRoomResponse> {
    let config = match req.config {
        None => return RoomResult::Err(error_response(ErrorCode::Unspecified, "missing config")),
        Some(c) => c,
    };

    let visibility = if config.visibility == proto_room::RoomVisibility::Private as i32 {
        RoomVisibility::Private
    } else {
        RoomVisibility::Public
    };

    let settings = CreateRoomSettings {
        title: "Room".into(), // proto CreateRoomRequest has no title field yet
        visibility,
        max_players: config.max_players.clamp(2, 6) as u8,
        password: config.password,
        allow_spectators: true,
        allow_mid_game_join: true,
        activity_area_id: None,
        country_code: None,
        region_code: None,
        city_code: None,
        timezone: None,
    };

    match svc.create_room(owner_id, owner_display_name, settings).await {
        Ok((room, invite_token)) => {
            let room_id = RoomId(room.id.clone());
            let snapshot = match svc.lobby().get(&room_id).await {
                Some(lobby) => {
                    lobby_to_proto_snapshot(&lobby)
                }
                None => room_record_to_proto_snapshot(&room),
            };
            // Embed invite token in the room_id field comment for now;
            // a real implementation would return it in a dedicated field.
            let _ = invite_token;
            RoomResult::Ok(proto_room::CreateRoomResponse {
                room_id: Some(game101_protocol::game101::common::RoomId { value: room.id.clone() }),
                snapshot: Some(snapshot),
            })
        }
        Err(e) => RoomResult::Err(room_error_response(&e)),
    }
}

pub async fn handle_list_public_rooms(
    svc: &RoomService,
    req: proto_room::ListPublicRoomsRequest,
) -> RoomResult<proto_room::ListPublicRoomsResponse> {
    let limit = req.limit.clamp(1, 50);
    match svc.list_public_rooms(limit, 0).await {
        Ok(rooms) => {
            let mut snapshots = Vec::with_capacity(rooms.len());
            for room in &rooms {
                if let Some(lobby) = svc.lobby().get(&RoomId(room.id.clone())).await {
                    snapshots.push(lobby_to_proto_snapshot(&lobby));
                } else {
                    snapshots.push(room_record_to_proto_snapshot(room));
                }
            }
            RoomResult::Ok(proto_room::ListPublicRoomsResponse {
                rooms: snapshots,
                next_cursor: None,
            })
        }
        Err(e) => RoomResult::Err(room_error_response(&e)),
    }
}

pub async fn handle_join_room(
    svc: &RoomService,
    user_id: UserId,
    display_name: String,
    req: proto_room::JoinRoomRequest,
) -> RoomResult<proto_room::RoomSnapshot> {
    let room_id = match req.room_id {
        None => return RoomResult::Err(error_response(ErrorCode::Unspecified, "missing room_id")),
        Some(rid) => RoomId(rid.value),
    };

    match svc
        .join_room(
            &room_id,
            user_id,
            display_name,
            req.as_spectator,
            req.seat_index.map(|i| i as usize),
            req.password.as_deref(),
            None,
        )
        .await
    {
        Ok(lobby) => {
            RoomResult::Ok(lobby_to_proto_snapshot(&lobby))
        }
        Err(e) => RoomResult::Err(room_error_response(&e)),
    }
}

pub async fn handle_leave_room(
    svc: &RoomService,
    user_id: &UserId,
    req: proto_room::LeaveRoomRequest,
) -> RoomResult<()> {
    let room_id = match req.room_id {
        None => return RoomResult::Err(error_response(ErrorCode::Unspecified, "missing room_id")),
        Some(rid) => RoomId(rid.value),
    };
    match svc.leave_room(&room_id, user_id).await {
        Ok(_) => RoomResult::Ok(()),
        Err(e) => RoomResult::Err(room_error_response(&e)),
    }
}

pub async fn handle_start_room_game(
    svc: &RoomService,
    user_id: &UserId,
    req: &proto_room::StartRoomGameRequest,
) -> RoomResult<()> {
    let room_id = match req.room_id.as_ref() {
        None => return RoomResult::Err(error_response(ErrorCode::Unspecified, "missing room_id")),
        Some(rid) => RoomId(rid.value.clone()),
    };

    let Some(lobby) = svc.lobby().get(&room_id).await else {
        return RoomResult::Err(error_response(
            ErrorCode::NotFound,
            "room is not active on this server",
        ));
    };

    if &lobby.owner_id != user_id {
        return RoomResult::Err(room_error_response(&RoomError::NotOwner));
    }
    if lobby.player_count() < 2 {
        return RoomResult::Err(room_error_response(&RoomError::NotEnoughPlayers));
    }

    RoomResult::Ok(())
}

// ── shared helper ─────────────────────────────────────────────────────────────

async fn friend_list_response(svc: &FriendService, user_id: &UserId) -> FriendResult {
    match svc.get_friend_list(user_id).await {
        Ok((friends, incoming, outgoing)) => {
            // For incoming/outgoing we return the UserProfile of the other party.
            // The service returns FriendshipRecords; for the proto response we only have
            // profiles. We map requester/addressee IDs to stub profiles here.
            // Full profiles require a UserService lookup — the gateway layer can enrich
            // them in stage 11. For now, we return minimal profiles with just the user ID.
            let incoming_profiles: Vec<_> = incoming
                .iter()
                .map(|r| proto_user::UserProfile {
                    id: Some(game101_protocol::game101::common::UserId { value: r.requester_id.clone() }),
                    ..Default::default()
                })
                .collect();
            let outgoing_profiles: Vec<_> = outgoing
                .iter()
                .map(|r| proto_user::UserProfile {
                    id: Some(game101_protocol::game101::common::UserId { value: r.addressee_id.clone() }),
                    ..Default::default()
                })
                .collect();

            FriendResult::Ok(proto_friend::FriendListResponse {
                friends: friends.iter().map(user_record_to_proto).collect(),
                incoming_requests: incoming_profiles,
                outgoing_requests: outgoing_profiles,
            })
        }
        Err(e) => FriendResult::Err(error_response(ErrorCode::Internal, e.to_string())),
    }
}
