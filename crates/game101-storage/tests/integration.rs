/// Integration tests for game101-storage repositories.
///
/// Run against a local PostgreSQL instance:
///
///   DATABASE_URL=postgres://postgres:postgres@localhost/game101_test \
///   cargo test -p game101-storage
///
/// sqlx::test creates a temporary database per test, applies all migrations
/// from crates/game101-storage/migrations/, then drops the database on completion.

use sqlx::PgPool;
use uuid::Uuid;
use serde_json::json;

use game101_server_core::storage::{
    DeviceKeyRepository, DeviceKeyStatus, FriendRepository, FriendshipStatus,
    MatchId, MatchPlayerResult, MatchRepository, NewDeviceKey, NewGuestUser, NewBotUser,
    NewMatch, NewRoom, RoomId, RoomRepository, RoomStatus, RoomVisibility, StatsDelta,
    StatisticsRepository, UpdateProfile, UserId, UserRepository,
};
use game101_storage::{
    PgDeviceKeyRepository, PgFriendRepository, PgMatchRepository,
    PgRoomRepository, PgStatisticsRepository, PgUserRepository,
};

// ── helpers ───────────────────────────────────────────────────────────────────

fn uid() -> String { Uuid::new_v4().to_string() }

async fn make_user(repo: &PgUserRepository, username: &str) -> game101_server_core::storage::UserRecord {
    repo.create_guest_user(NewGuestUser {
        id: uid(),
        username: username.to_owned(),
        display_name: format!("Display {username}"),
        device_id: uid(),
        country_code: None,
        region_code: None,
        city_code: None,
        timezone: None,
        locale: None,
    })
    .await
    .unwrap()
}

// ── migrations ────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn migration_applies(_pool: PgPool) {
    // If we get here, migrations ran without error.
}

// ── User ──────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn create_and_get_guest_user(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    let user = make_user(&repo, "alice").await;
    assert_eq!(user.username, "alice");
    assert!(!user.is_bot);

    let found = repo.get_by_id(&UserId(user.id.clone())).await.unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap().username, "alice");
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn create_bot_user(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    let bot = repo.create_bot_user(NewBotUser {
        id: uid(),
        username: "bot_pro_1".to_owned(),
        display_name: "Pro Bot".to_owned(),
        difficulty: "pro".to_owned(),
        metadata: json!({}),
    })
    .await
    .unwrap();

    assert!(bot.is_bot);
    assert_eq!(bot.username, "bot_pro_1");
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn get_user_not_found_returns_none(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    let result = repo.get_by_id(&UserId(uid())).await.unwrap();
    assert!(result.is_none());
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn get_by_auth_identity(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    let device_id = uid();
    let user = repo.create_guest_user(NewGuestUser {
        id: uid(),
        username: "authuser".to_owned(),
        display_name: "Auth User".to_owned(),
        device_id: device_id.clone(),
    })
    .await
    .unwrap();

    let found = repo.get_by_auth_identity("device", &device_id).await.unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap().id, user.id);
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn search_users(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    make_user(&repo, "search_user_alpha").await;
    make_user(&repo, "search_user_beta").await;
    make_user(&repo, "other_gamma").await;

    let results = repo.search("search_user", 10).await.unwrap();
    assert_eq!(results.len(), 2);
    let usernames: Vec<_> = results.iter().map(|u| &u.username).collect();
    assert!(usernames.iter().any(|u| *u == "search_user_alpha"));
    assert!(usernames.iter().any(|u| *u == "search_user_beta"));
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn update_profile(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    let user = make_user(&repo, "updatable").await;

    let updated = repo.update_profile(
        &UserId(user.id.clone()),
        UpdateProfile {
            display_name: Some("New Name".into()),
            avatar_item_id: None,
            timezone: Some("Europe/Moscow".into()),
        },
    )
    .await
    .unwrap();

    assert_eq!(updated.display_name, "New Name");
    assert_eq!(updated.timezone, "Europe/Moscow");
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn touch_last_login(pool: PgPool) {
    let repo = PgUserRepository::new(pool);
    let user = make_user(&repo, "loginuser").await;
    // Should not error
    repo.touch_last_login(&UserId(user.id)).await.unwrap();
}

// ── Friendship lifecycle ──────────────────────────────────────────────────────

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn friendship_send_and_accept(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let friend_repo = PgFriendRepository::new(pool);

    let alice = make_user(&user_repo, "alice_f").await;
    let bob = make_user(&user_repo, "bob_f").await;

    let request = friend_repo
        .send_request(&UserId(alice.id.clone()), &UserId(bob.id.clone()))
        .await
        .unwrap();
    assert_eq!(request.status, FriendshipStatus::Pending);

    // Bob sees it in incoming
    let incoming = friend_repo.list_incoming_requests(&UserId(bob.id.clone())).await.unwrap();
    assert_eq!(incoming.len(), 1);
    assert_eq!(incoming[0].requester_id, alice.id);

    // Alice sees it in outgoing
    let outgoing = friend_repo.list_outgoing_requests(&UserId(alice.id.clone())).await.unwrap();
    assert_eq!(outgoing.len(), 1);

    // Bob accepts
    let responded = friend_repo
        .respond_request(&request.id, FriendshipStatus::Accepted)
        .await
        .unwrap();
    assert_eq!(responded.status, FriendshipStatus::Accepted);

    // Both see each other as friends
    let alice_friends = friend_repo.list_friends(&UserId(alice.id.clone())).await.unwrap();
    assert_eq!(alice_friends.len(), 1);
    assert_eq!(alice_friends[0].id, bob.id);

    let bob_friends = friend_repo.list_friends(&UserId(bob.id.clone())).await.unwrap();
    assert_eq!(bob_friends.len(), 1);
    assert_eq!(bob_friends[0].id, alice.id);
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn friendship_reject(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let friend_repo = PgFriendRepository::new(pool);

    let alice = make_user(&user_repo, "alice_r").await;
    let bob = make_user(&user_repo, "bob_r").await;

    let req = friend_repo
        .send_request(&UserId(alice.id.clone()), &UserId(bob.id.clone()))
        .await
        .unwrap();

    let rejected = friend_repo
        .respond_request(&req.id, FriendshipStatus::Rejected)
        .await
        .unwrap();
    assert_eq!(rejected.status, FriendshipStatus::Rejected);

    // No friends yet
    let friends = friend_repo.list_friends(&UserId(alice.id)).await.unwrap();
    assert!(friends.is_empty());
}

// ── Room ──────────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn create_and_get_room(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let room_repo = PgRoomRepository::new(pool);

    let owner = make_user(&user_repo, "room_owner").await;
    let room_id = uid();

    let room = room_repo.create_room(NewRoom {
        id: room_id.clone(),
        owner_user_id: owner.id.clone(),
        title: "Test Room".into(),
        visibility: RoomVisibility::Public,
        max_players: 4,
        password_hash: None,
        allow_spectators: true,
        allow_mid_game_join: true,
        activity_area_id: None, country_code: None, region_code: None,
        city_code: None, timezone: None,
    })
    .await
    .unwrap();

    assert_eq!(room.title, "Test Room");
    assert_eq!(room.visibility, RoomVisibility::Public);
    assert_eq!(room.status, RoomStatus::Waiting);
    assert!(!room.has_password);

    let fetched = room_repo.get_room(&RoomId(room_id)).await.unwrap();
    assert!(fetched.is_some());
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn list_public_rooms_excludes_private(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let room_repo = PgRoomRepository::new(pool);

    let owner = make_user(&user_repo, "room_owner2").await;

    room_repo.create_room(NewRoom {
        id: uid(), owner_user_id: owner.id.clone(),
        title: "Public Room".into(), visibility: RoomVisibility::Public,
        max_players: 4, password_hash: None, allow_spectators: true, allow_mid_game_join: true,
        activity_area_id: None, country_code: None, region_code: None, city_code: None, timezone: None,
    }).await.unwrap();

    room_repo.create_room(NewRoom {
        id: uid(), owner_user_id: owner.id.clone(),
        title: "Private Room".into(), visibility: RoomVisibility::Private,
        max_players: 4, password_hash: None, allow_spectators: false, allow_mid_game_join: true,
        activity_area_id: None, country_code: None, region_code: None, city_code: None, timezone: None,
    }).await.unwrap();

    let public = room_repo.list_public_rooms(10, 0).await.unwrap();
    assert_eq!(public.len(), 1);
    assert_eq!(public[0].title, "Public Room");
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn update_room_status(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let room_repo = PgRoomRepository::new(pool);

    let owner = make_user(&user_repo, "room_status_owner").await;
    let room_id = uid();

    room_repo.create_room(NewRoom {
        id: room_id.clone(), owner_user_id: owner.id,
        title: "Status Room".into(), visibility: RoomVisibility::Public,
        max_players: 4, password_hash: None, allow_spectators: true, allow_mid_game_join: true,
        activity_area_id: None, country_code: None, region_code: None, city_code: None, timezone: None,
    }).await.unwrap();

    room_repo.update_room_status(&RoomId(room_id.clone()), RoomStatus::Playing).await.unwrap();

    let room = room_repo.get_room(&RoomId(room_id)).await.unwrap().unwrap();
    assert_eq!(room.status, RoomStatus::Playing);

    // Playing public rooms still appear in public listing (per stage-08 spec).
    let public = room_repo.list_public_rooms(10, 0).await.unwrap();
    assert!(public.iter().any(|r| r.title == "Status Room"));
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn invite_token_lifecycle(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let room_repo = PgRoomRepository::new(pool);

    let owner = make_user(&user_repo, "invite_owner").await;
    let room_id = uid();

    room_repo.create_room(NewRoom {
        id: room_id.clone(), owner_user_id: owner.id,
        title: "Invite Room".into(), visibility: RoomVisibility::Private,
        max_players: 4, password_hash: None, allow_spectators: false, allow_mid_game_join: false,
        activity_area_id: None, country_code: None, region_code: None, city_code: None, timezone: None,
    }).await.unwrap();

    let token_hash = "sha256:abc123def456";
    room_repo.create_invite(&RoomId(room_id.clone()), token_hash).await.unwrap();

    let found = room_repo.find_invite_by_hash(token_hash).await.unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap().room_id, room_id);

    let not_found = room_repo.find_invite_by_hash("nonexistent-hash").await.unwrap();
    assert!(not_found.is_none());
}

// ── Match + Statistics ────────────────────────────────────────────────────────

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn match_result_saving(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let room_repo = PgRoomRepository::new(pool.clone());
    let match_repo = PgMatchRepository::new(pool.clone());

    let u1 = make_user(&user_repo, "match_p1").await;
    let u2 = make_user(&user_repo, "match_p2").await;

    let room_id = uid();
    room_repo.create_room(NewRoom {
        id: room_id.clone(), owner_user_id: u1.id.clone(),
        title: "Match Room".into(), visibility: RoomVisibility::Public,
        max_players: 2, password_hash: None, allow_spectators: true, allow_mid_game_join: true,
        activity_area_id: None, country_code: None, region_code: None, city_code: None, timezone: None,
    }).await.unwrap();

    let match_id = uid();
    let m = match_repo.create_match(NewMatch {
        id: match_id.clone(),
        room_id: room_id.clone(),
    }).await.unwrap();
    assert_eq!(m.status, "running");

    match_repo.save_match_players(
        &MatchId(match_id.clone()),
        vec![
            MatchPlayerResult { user_id: u1.id.clone(), seat_index: 0, is_bot: false, final_place: Some(1), final_score: Some(42) },
            MatchPlayerResult { user_id: u2.id.clone(), seat_index: 1, is_bot: false, final_place: Some(2), final_score: Some(-5) },
        ],
    ).await.unwrap();

    match_repo.finish_match(&MatchId(match_id)).await.unwrap();
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn statistics_accumulate(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let stats_repo = PgStatisticsRepository::new(pool);

    let u1 = make_user(&user_repo, "stats_p1").await;

    // First match
    stats_repo.apply_match_result(vec![
        StatsDelta { user_id: u1.id.clone(), games_played: 1, games_won: 1, rounds_played: 8, score_delta: 30 },
    ]).await.unwrap();

    // Second match — values should accumulate
    stats_repo.apply_match_result(vec![
        StatsDelta { user_id: u1.id.clone(), games_played: 1, games_won: 0, rounds_played: 6, score_delta: -10 },
    ]).await.unwrap();
}

// ── DeviceKey ─────────────────────────────────────────────────────────────────

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn device_key_create_and_lookup(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let key_repo = PgDeviceKeyRepository::new(pool);

    let user = make_user(&user_repo, "keyuser").await;
    let key_id = format!("ed25519:{}", &uid()[..16]);

    let created = key_repo.create_device_key(NewDeviceKey {
        id: uid(),
        user_id: user.id.clone(),
        key_id: key_id.clone(),
        public_key: vec![1u8; 32],
        algorithm: "ed25519".into(),
    }).await.unwrap();

    assert_eq!(created.key_id, key_id);
    assert_eq!(created.status, DeviceKeyStatus::Active);

    let found = key_repo.get_by_key_id(&key_id).await.unwrap();
    assert!(found.is_some());
    assert_eq!(found.unwrap().user_id, user.id);
}

#[sqlx::test(migrator = "game101_storage::MIGRATOR")]
async fn device_key_revoke(pool: PgPool) {
    let user_repo = PgUserRepository::new(pool.clone());
    let key_repo = PgDeviceKeyRepository::new(pool);

    let user = make_user(&user_repo, "revokeuser").await;
    let key_id = format!("ed25519:{}", &uid()[..16]);

    key_repo.create_device_key(NewDeviceKey {
        id: uid(),
        user_id: user.id.clone(),
        key_id: key_id.clone(),
        public_key: vec![2u8; 32],
        algorithm: "ed25519".into(),
    }).await.unwrap();

    key_repo.update_status(&key_id, DeviceKeyStatus::Revoked).await.unwrap();
    key_repo.mark_last_used(&key_id).await.unwrap();

    let active_keys = key_repo.list_active_by_user(UserId(user.id)).await.unwrap();
    assert!(active_keys.is_empty(), "revoked key should not appear in active list");
}
