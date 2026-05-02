use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::errors::{AuthError, BotSeedError, FriendError, UserError};
use crate::runtime::{RuntimeSession, RuntimeStateStore, SessionId};
use crate::storage::{
    FriendRepository, FriendshipRecord, FriendshipStatus, NewBotUser, NewGuestUser,
    RepositoryError, UserRecord, UserId, UserRepository,
};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

const SESSION_TTL: Duration = Duration::from_secs(24 * 3600);

// ─────────────────────────────────────────────────────────────────────────────
// AuthService
// ─────────────────────────────────────────────────────────────────────────────

pub struct AuthService {
    users:   Arc<dyn UserRepository>,
    runtime: Arc<dyn RuntimeStateStore>,
}

impl AuthService {
    pub fn new(users: Arc<dyn UserRepository>, runtime: Arc<dyn RuntimeStateStore>) -> Self {
        Self { users, runtime }
    }

    /// Guest authentication.
    ///
    /// Looks up auth identity `(provider='guest_device', subject=device_id)`.
    /// - If exists: returns existing user + new session.
    /// - If absent: creates user, auth identity, and session.
    pub async fn auth_guest(
        &self,
        device_id: &str,
        preferred_username: Option<&str>,
        display_name: Option<&str>,
    ) -> Result<(UserRecord, SessionId), AuthError> {
        if device_id.is_empty() {
            return Err(AuthError::EmptyDeviceId);
        }

        let user = match self.users.get_by_auth_identity("guest_device", device_id).await? {
            Some(existing) => {
                if existing.is_bot {
                    return Err(AuthError::BotCannotAuthenticate);
                }
                self.users.touch_last_login(&UserId(existing.id.clone())).await?;
                existing
            }
            None => {
                let username = preferred_username
                    .map(|s| s.to_owned())
                    .unwrap_or_else(|| format!("guest_{}", &Uuid::new_v4().to_string()[..8]));
                let name = display_name.unwrap_or(&username).to_owned();
                self.users
                    .create_guest_user(NewGuestUser {
                        id: Uuid::new_v4().to_string(),
                        username,
                        display_name: name,
                        device_id: device_id.to_owned(),
                        country_code: None,
                        region_code: None,
                        city_code: None,
                        timezone: None,
                        locale: None,
                    })
                    .await?
            }
        };

        let now = now_ms();
        let session = RuntimeSession {
            session_id: SessionId(Uuid::new_v4().to_string()),
            user_id: UserId(user.id.clone()),
            created_at: now,
            expires_at: now + SESSION_TTL.as_millis() as i64,
            active_room_id: None,
        };
        let session_id = session.session_id.clone();
        self.runtime
            .save_session(session, SESSION_TTL)
            .await
            .map_err(|e| AuthError::Session(e.to_string()))?;

        Ok((user, session_id))
    }

    /// Refresh or validate an existing session.
    pub async fn load_session(&self, session_id: &str) -> Result<Option<RuntimeSession>, AuthError> {
        self.runtime
            .load_session(SessionId(session_id.to_owned()))
            .await
            .map_err(|e| AuthError::Session(e.to_string()))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// UserService
// ─────────────────────────────────────────────────────────────────────────────

pub struct UserService {
    users: Arc<dyn UserRepository>,
}

impl UserService {
    pub fn new(users: Arc<dyn UserRepository>) -> Self { Self { users } }

    /// Search users by username/display-name prefix or exact match.
    ///
    /// Enforces minimum 2-character query and maximum 20 results.
    pub async fn search(&self, query: &str, limit: u32) -> Result<Vec<UserRecord>, UserError> {
        if query.len() < 2 {
            return Err(UserError::QueryTooShort);
        }
        let limit = limit.min(20) as i64;
        Ok(self.users.search(query, limit).await?)
    }

    pub async fn get_by_id(&self, user_id: &UserId) -> Result<Option<UserRecord>, UserError> {
        Ok(self.users.get_by_id(user_id).await?)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// FriendService
// ─────────────────────────────────────────────────────────────────────────────

pub struct FriendService {
    friends: Arc<dyn FriendRepository>,
    users:   Arc<dyn UserRepository>,
}

impl FriendService {
    pub fn new(friends: Arc<dyn FriendRepository>, users: Arc<dyn UserRepository>) -> Self {
        Self { friends, users }
    }

    /// Send a friend request.
    ///
    /// - Rejects self-friending.
    /// - If a reverse pending request exists, accepts it instead.
    /// - If a pending request from requester already exists, returns `Duplicate`.
    pub async fn send_request(
        &self,
        requester: &UserId,
        addressee: &UserId,
    ) -> Result<FriendshipRecord, FriendError> {
        if requester.0 == addressee.0 {
            return Err(FriendError::CannotFriendSelf);
        }

        // Check for existing request in either direction
        if let Some(existing) = self.friends.find_request_between(requester, addressee).await? {
            match existing.status {
                FriendshipStatus::Accepted => return Ok(existing),
                FriendshipStatus::Pending if existing.requester_id == requester.0 => {
                    // Duplicate outgoing request
                    return Err(FriendError::Duplicate);
                }
                FriendshipStatus::Pending => {
                    // Reverse pending: the addressee already sent us a request — accept it.
                    return Ok(self.friends.respond_request(&existing.id, FriendshipStatus::Accepted).await?);
                }
                _ => {}
            }
        }

        Ok(self.friends.send_request(requester, addressee).await?)
    }

    pub async fn respond_request(
        &self,
        requester_id: &UserId,
        responder_id: &UserId,
        accept: bool,
    ) -> Result<FriendshipRecord, FriendError> {
        let existing = self
            .friends
            .find_request_between(requester_id, responder_id)
            .await?
            .ok_or(FriendError::NotFound)?;

        if existing.status != FriendshipStatus::Pending {
            return Err(FriendError::NotFound);
        }

        // Only the addressee of the original request can respond
        if existing.addressee_id != responder_id.0 {
            return Err(FriendError::NotFound);
        }

        let new_status = if accept { FriendshipStatus::Accepted } else { FriendshipStatus::Rejected };
        Ok(self.friends.respond_request(&existing.id, new_status).await?)
    }

    pub async fn get_friend_list(
        &self,
        user_id: &UserId,
    ) -> Result<(Vec<UserRecord>, Vec<FriendshipRecord>, Vec<FriendshipRecord>), FriendError> {
        let (friends, incoming, outgoing) = tokio::try_join!(
            self.friends.list_friends(user_id),
            self.friends.list_incoming_requests(user_id),
            self.friends.list_outgoing_requests(user_id),
        )
        .map_err(FriendError::Repo)?;
        Ok((friends, incoming, outgoing))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// BotUserService + seeder
// ─────────────────────────────────────────────────────────────────────────────

/// Stable namespace UUID used for deterministic bot user IDs (UUID v5).
const BOT_NAMESPACE: Uuid = uuid::uuid!("6ba7b810-9dad-11d1-80b4-00c04fd430c8");

struct BotProfile {
    username:     &'static str,
    display_name: &'static str,
    difficulty:   &'static str,
}

const DEFAULT_BOTS: &[BotProfile] = &[
    BotProfile { username: "SiberianBot01", display_name: "Siberian Bot", difficulty: "intermediate" },
    BotProfile { username: "CardWolf",      display_name: "Card Wolf",    difficulty: "pro" },
    BotProfile { username: "QueenHunter",   display_name: "Queen Hunter", difficulty: "pro" },
    BotProfile { username: "LuckySeven",    display_name: "Lucky Seven",  difficulty: "intermediate" },
    BotProfile { username: "SpadeKing",     display_name: "Spade King",   difficulty: "dummy" },
];

pub struct BotUserService {
    users: Arc<dyn UserRepository>,
}

impl BotUserService {
    pub fn new(users: Arc<dyn UserRepository>) -> Self { Self { users } }

    /// Seed default bot profiles idempotently.
    ///
    /// Uses UUID v5 for stable IDs — re-running this is safe.
    pub async fn seed_defaults(&self) -> Result<Vec<UserRecord>, BotSeedError> {
        let mut bots = Vec::with_capacity(DEFAULT_BOTS.len());
        for profile in DEFAULT_BOTS {
            let bot_id = Uuid::new_v5(&BOT_NAMESPACE, profile.username.as_bytes()).to_string();
            let user = match self.users.get_by_id(&UserId(bot_id.clone())).await? {
                Some(existing) => existing,
                None => {
                    let result = self.users.create_bot_user(NewBotUser {
                        id: bot_id,
                        username: profile.username.to_owned(),
                        display_name: profile.display_name.to_owned(),
                        difficulty: profile.difficulty.to_owned(),
                        metadata: serde_json::json!({}),
                    }).await;
                    match result {
                        Ok(u) => u,
                        Err(RepositoryError::Conflict(_)) => {
                            // Race condition or re-seed: look up the existing record
                            self.users
                                .get_by_id(&UserId(Uuid::new_v5(&BOT_NAMESPACE, profile.username.as_bytes()).to_string()))
                                .await?
                                .ok_or_else(|| RepositoryError::Database("bot disappeared after conflict".into()))?
                        }
                        Err(e) => return Err(BotSeedError::Repo(e)),
                    }
                }
            };
            bots.push(user);
        }
        Ok(bots)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// RoomService
// ─────────────────────────────────────────────────────────────────────────────

use crate::room::{
    ActiveRoomLobbyState, LobbyService, RoomError,
    generate_invite_token, hash_password,
};
use crate::storage::{
    NewRoom, RoomId, RoomRecord, RoomRepository, RoomStatus, RoomVisibility,
};

pub struct CreateRoomSettings {
    pub title: String,
    pub visibility: RoomVisibility,
    pub max_players: u8,
    pub password: Option<String>,
    pub allow_spectators: bool,
    pub allow_mid_game_join: bool,
    pub activity_area_id: Option<String>,
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: Option<String>,
}

impl CreateRoomSettings {
    pub fn validate(&self) -> Result<(), RoomError> {
        if self.title.len() < 3 || self.title.len() > 64 {
            return Err(RoomError::InvalidTitle);
        }
        if self.max_players < 2 || self.max_players > 6 {
            return Err(RoomError::InvalidMaxPlayers);
        }
        Ok(())
    }
}

/// Service for room CRUD and lobby management (stage 08).
///
/// Combines persistent DB operations (`RoomRepository`) with in-memory
/// active participant state (`LobbyService`).
pub struct RoomService {
    rooms: Arc<dyn RoomRepository>,
    lobby: Arc<LobbyService>,
}

impl RoomService {
    pub fn new(rooms: Arc<dyn RoomRepository>) -> Self {
        Self { rooms, lobby: LobbyService::new() }
    }

    pub fn new_with_lobby(rooms: Arc<dyn RoomRepository>, lobby: Arc<LobbyService>) -> Self {
        Self { rooms, lobby }
    }

    pub fn lobby(&self) -> Arc<LobbyService> {
        self.lobby.clone()
    }

    /// Create a new room.
    ///
    /// Returns the `RoomRecord` and, for private rooms, the plain invite token
    /// (stored only once — caller must forward it to the owner immediately).
    pub async fn create_room(
        &self,
        owner_id: &UserId,
        owner_display_name: String,
        settings: CreateRoomSettings,
    ) -> Result<(RoomRecord, Option<String>), RoomError> {
        settings.validate()?;

        let room_id_str = Uuid::new_v4().to_string();
        let password_hash = settings.password.as_deref().map(hash_password);

        let room = self
            .rooms
            .create_room(NewRoom {
                id: room_id_str.clone(),
                owner_user_id: owner_id.0.clone(),
                title: settings.title.clone(),
                visibility: settings.visibility.clone(),
                max_players: settings.max_players as i32,
                password_hash,
                allow_spectators: settings.allow_spectators,
                allow_mid_game_join: settings.allow_mid_game_join,
                activity_area_id: settings.activity_area_id.clone(),
                country_code: settings.country_code.clone(),
                region_code: settings.region_code.clone(),
                city_code: settings.city_code.clone(),
                timezone: settings.timezone.clone(),
            })
            .await?;

        // Initialise in-memory lobby state.
        self.lobby
            .insert(ActiveRoomLobbyState {
                room_id: RoomId(room.id.clone()),
                owner_id: owner_id.clone(),
                seats: {
                    let mut seats = vec![None; settings.max_players as usize];
                    seats[0] = Some(owner_id.clone());
                    seats
                },
                spectators: vec![],
                max_players: settings.max_players,
                allow_spectators: settings.allow_spectators,
                revision: 1,
                display_names: {
                    let mut m = std::collections::HashMap::new();
                    m.insert(owner_id.0.clone(), owner_display_name);
                    m
                },
            })
            .await;

        // For private rooms generate a one-shot invite token.
        let plain_invite = if settings.visibility == RoomVisibility::Private {
            let (plain, hash) = generate_invite_token();
            self.rooms.create_invite(&RoomId(room.id.clone()), &hash).await?;
            Some(plain)
        } else {
            None
        };

        Ok((room, plain_invite))
    }

    /// List rooms visible to the public (public, waiting or playing, not closed).
    pub async fn list_public_rooms(
        &self,
        limit: u32,
        offset: u64,
    ) -> Result<Vec<RoomRecord>, RoomError> {
        Ok(self.rooms.list_public_rooms(limit.min(50) as i64, offset as i64).await?)
    }

    /// Join a room.
    ///
    /// For private rooms the caller must supply the plain invite token.
    pub async fn join_room(
        &self,
        room_id: &RoomId,
        user_id: UserId,
        display_name: String,
        as_spectator: bool,
        seat_index_1_based: Option<usize>,
        password: Option<&str>,
        invite_token: Option<&str>,
    ) -> Result<ActiveRoomLobbyState, RoomError> {
        let record = self
            .rooms
            .get_room(room_id)
            .await?
            .ok_or_else(|| RoomError::NotFound(room_id.0.clone()))?;

        if record.visibility == RoomVisibility::Private {
            let plain = invite_token.ok_or(RoomError::InviteRequired)?;
            // Tokens are stored as SHA-256 hashes; hash the provided plain token.
            let token_hash = hash_password(plain);
            let invite = self
                .rooms
                .find_invite_by_hash(&token_hash)
                .await?
                .ok_or(RoomError::InvalidInvite)?;
            if invite.room_id != room_id.0 {
                return Err(RoomError::InvalidInvite);
            }
        }

        // Password check: for MVP we only verify there IS a password required.
        // A production implementation would fetch and compare the stored hash.
        if record.has_password && password.is_none() {
            return Err(RoomError::InvalidPassword);
        }

        self.lobby.join(room_id, user_id, display_name, as_spectator, seat_index_1_based).await
    }

    /// Leave a room.
    pub async fn leave_room(
        &self,
        room_id: &RoomId,
        user_id: &UserId,
    ) -> Result<ActiveRoomLobbyState, RoomError> {
        let lobby = self.lobby.leave(room_id, user_id).await?;
        let empty_players = lobby.seats.iter().all(|seat| seat.is_none());
        if empty_players && lobby.spectators.is_empty() {
            self.rooms.update_room_status(room_id, RoomStatus::Closed).await?;
            self.lobby.remove(room_id).await;
        }
        Ok(lobby)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Unit tests (pure in-memory mocks — no DB required)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use crate::runtime::RoomSnapshotBlob;
    use crate::storage::RoomId;

    // ── Minimal in-memory mocks ───────────────────────────────────────────────

    #[derive(Default)]
    struct MockUsers {
        by_id: Mutex<HashMap<String, UserRecord>>,
        by_identity: Mutex<HashMap<(String, String), String>>,
    }

    #[async_trait::async_trait]
    impl UserRepository for MockUsers {
        async fn create_guest_user(&self, input: NewGuestUser) -> Result<UserRecord, RepositoryError> {
            let record = UserRecord {
                id: input.id.clone(),
                username: input.username.clone(),
                display_name: input.display_name.clone(),
                avatar_item_id: None,
                timezone: input.timezone.unwrap_or_else(|| "UTC".into()),
                is_bot: false,
                country_code: input.country_code,
                region_code: input.region_code,
                city_code: input.city_code,
                activity_area_id: None,
                locale: input.locale,
            };
            self.by_id.lock().unwrap().insert(input.id.clone(), record.clone());
            self.by_identity.lock().unwrap()
                .insert(("guest_device".into(), input.device_id), input.id);
            Ok(record)
        }

        async fn create_bot_user(&self, input: NewBotUser) -> Result<UserRecord, RepositoryError> {
            if self.by_id.lock().unwrap().contains_key(&input.id) {
                return Err(RepositoryError::Conflict("already exists".into()));
            }
            let record = UserRecord {
                id: input.id.clone(),
                username: input.username.clone(),
                display_name: input.display_name.clone(),
                avatar_item_id: None,
                timezone: "UTC".into(),
                is_bot: true,
                country_code: None,
                region_code: None,
                city_code: None,
                activity_area_id: None,
                locale: None,
            };
            self.by_id.lock().unwrap().insert(input.id, record.clone());
            Ok(record)
        }

        async fn get_by_id(&self, user_id: &UserId) -> Result<Option<UserRecord>, RepositoryError> {
            Ok(self.by_id.lock().unwrap().get(&user_id.0).cloned())
        }

        async fn get_by_auth_identity(&self, provider: &str, subject: &str) -> Result<Option<UserRecord>, RepositoryError> {
            let key = (provider.to_owned(), subject.to_owned());
            let id = self.by_identity.lock().unwrap().get(&key).cloned();
            match id {
                None => Ok(None),
                Some(uid) => self.get_by_id(&UserId(uid)).await,
            }
        }

        async fn search(&self, query: &str, limit: i64) -> Result<Vec<UserRecord>, RepositoryError> {
            let q = query.to_lowercase();
            let users: Vec<UserRecord> = self.by_id.lock().unwrap().values()
                .filter(|u| u.username.to_lowercase().contains(&q) || u.display_name.to_lowercase().contains(&q))
                .take(limit as usize)
                .cloned()
                .collect();
            Ok(users)
        }

        async fn update_profile(&self, user_id: &UserId, _update: crate::storage::UpdateProfile) -> Result<UserRecord, RepositoryError> {
            self.get_by_id(user_id).await?.ok_or(RepositoryError::NotFound)
        }

        async fn touch_last_login(&self, _user_id: &UserId) -> Result<(), RepositoryError> { Ok(()) }
    }

    impl MockUsers {
        /// Plant a bot user whose `guest_device` identity maps to `device_id`.
        /// Used to simulate a bot account that a malicious client tries to log in as.
        fn insert_bot_with_device(&self, user_id: &str, device_id: &str) {
            let record = UserRecord {
                id: user_id.to_owned(),
                username: format!("bot_{user_id}"),
                display_name: "Bot".to_owned(),
                avatar_item_id: None,
                timezone: "UTC".into(),
                is_bot: true,
                country_code: None,
                region_code: None,
                city_code: None,
                activity_area_id: None,
                locale: None,
            };
            self.by_id.lock().unwrap().insert(user_id.to_owned(), record);
            self.by_identity.lock().unwrap()
                .insert(("guest_device".into(), device_id.to_owned()), user_id.to_owned());
        }
    }

    #[derive(Default)]
    struct MockFriends {
        records: Mutex<Vec<FriendshipRecord>>,
        next_id: Mutex<u32>,
    }

    impl MockFriends {
        fn new_id(&self) -> String {
            let mut n = self.next_id.lock().unwrap();
            *n += 1;
            n.to_string()
        }
    }

    #[async_trait::async_trait]
    impl FriendRepository for MockFriends {
        async fn send_request(&self, requester: &UserId, addressee: &UserId) -> Result<FriendshipRecord, RepositoryError> {
            let rec = FriendshipRecord {
                id: self.new_id(),
                requester_id: requester.0.clone(),
                addressee_id: addressee.0.clone(),
                status: FriendshipStatus::Pending,
            };
            self.records.lock().unwrap().push(rec.clone());
            Ok(rec)
        }

        async fn respond_request(&self, friendship_id: &str, status: FriendshipStatus) -> Result<FriendshipRecord, RepositoryError> {
            let mut recs = self.records.lock().unwrap();
            if let Some(r) = recs.iter_mut().find(|r| r.id == friendship_id) {
                r.status = status;
                return Ok(r.clone());
            }
            Err(RepositoryError::NotFound)
        }

        async fn list_friends(&self, user_id: &UserId) -> Result<Vec<UserRecord>, RepositoryError> {
            let _ = user_id;
            Ok(vec![])
        }

        async fn list_incoming_requests(&self, user_id: &UserId) -> Result<Vec<FriendshipRecord>, RepositoryError> {
            let recs = self.records.lock().unwrap();
            Ok(recs.iter().filter(|r| r.addressee_id == user_id.0 && r.status == FriendshipStatus::Pending).cloned().collect())
        }

        async fn list_outgoing_requests(&self, user_id: &UserId) -> Result<Vec<FriendshipRecord>, RepositoryError> {
            let recs = self.records.lock().unwrap();
            Ok(recs.iter().filter(|r| r.requester_id == user_id.0 && r.status == FriendshipStatus::Pending).cloned().collect())
        }

        async fn find_request_between(&self, a: &UserId, b: &UserId) -> Result<Option<FriendshipRecord>, RepositoryError> {
            let recs = self.records.lock().unwrap();
            Ok(recs.iter().find(|r|
                (r.requester_id == a.0 && r.addressee_id == b.0) ||
                (r.requester_id == b.0 && r.addressee_id == a.0)
            ).cloned())
        }
    }

    struct MockRuntime {
        sessions: Mutex<HashMap<String, RuntimeSession>>,
    }

    impl MockRuntime {
        fn new() -> Self { Self { sessions: Mutex::new(HashMap::new()) } }
    }

    #[async_trait::async_trait]
    impl RuntimeStateStore for MockRuntime {
        async fn try_claim_room(&self, _: RoomId, _: &str, _: Duration) -> Result<crate::runtime::ClaimResult, crate::runtime::RuntimeStoreError> {
            Ok(crate::runtime::ClaimResult::Claimed)
        }
        async fn renew_room_claim(&self, _: RoomId, _: &str, _: Duration) -> Result<(), crate::runtime::RuntimeStoreError> { Ok(()) }
        async fn release_room_claim(&self, _: RoomId, _: &str) -> Result<(), crate::runtime::RuntimeStoreError> { Ok(()) }
        async fn save_room_snapshot(&self, _: RoomId, _: u64, _: Vec<u8>) -> Result<(), crate::runtime::RuntimeStoreError> { Ok(()) }
        async fn load_room_snapshot(&self, _: RoomId) -> Result<Option<RoomSnapshotBlob>, crate::runtime::RuntimeStoreError> { Ok(None) }
        async fn save_session(&self, session: RuntimeSession, _: Duration) -> Result<(), crate::runtime::RuntimeStoreError> {
            self.sessions.lock().unwrap().insert(session.session_id.0.clone(), session);
            Ok(())
        }
        async fn load_session(&self, session_id: SessionId) -> Result<Option<RuntimeSession>, crate::runtime::RuntimeStoreError> {
            Ok(self.sessions.lock().unwrap().get(&session_id.0).cloned())
        }
    }

    fn users() -> Arc<MockUsers> { Arc::new(MockUsers::default()) }
    fn friends() -> Arc<MockFriends> { Arc::new(MockFriends::default()) }
    fn runtime() -> Arc<MockRuntime> { Arc::new(MockRuntime::new()) }

    fn alice() -> UserId { UserId("alice".into()) }
    fn bob() -> UserId { UserId("bob".into()) }

    // ── Auth ──────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn guest_auth_creates_user() {
        let u = users();
        let svc = AuthService::new(u.clone(), runtime());
        let (user, _session) = svc.auth_guest("device-001", None, None).await.unwrap();
        assert!(!user.is_bot);
        assert!(user.username.starts_with("guest_"));
    }

    #[tokio::test]
    async fn same_device_returns_same_user() {
        let u = users();
        let svc = AuthService::new(u.clone(), runtime());
        let (u1, _) = svc.auth_guest("device-xyz", Some("alice"), Some("Alice")).await.unwrap();
        let (u2, _) = svc.auth_guest("device-xyz", None, None).await.unwrap();
        assert_eq!(u1.id, u2.id);
    }

    #[tokio::test]
    async fn session_is_stored() {
        let rt = runtime();
        let svc = AuthService::new(users(), rt.clone());
        let (_, session_id) = svc.auth_guest("device-abc", None, None).await.unwrap();
        let loaded = rt.load_session(session_id.clone()).await.unwrap();
        assert!(loaded.is_some());
        assert_eq!(loaded.unwrap().session_id, session_id);
    }

    #[tokio::test]
    async fn empty_device_id_rejected() {
        let svc = AuthService::new(users(), runtime());
        assert!(svc.auth_guest("", None, None).await.is_err());
    }

    #[tokio::test]
    async fn bot_user_cannot_authenticate() {
        let u = users();
        u.insert_bot_with_device("bot-001", "device-bot-001");
        let svc = AuthService::new(u, runtime());
        let err = svc.auth_guest("device-bot-001", None, None).await.unwrap_err();
        assert!(matches!(err, crate::errors::AuthError::BotCannotAuthenticate));
    }

    // ── User search ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn search_requires_two_chars() {
        let svc = UserService::new(users());
        assert!(svc.search("a", 10).await.is_err());
        assert!(svc.search("al", 10).await.is_ok());
    }

    #[tokio::test]
    async fn search_respects_limit() {
        let u = users();
        // Insert 5 users matching "test"
        for i in 0..5u8 {
            u.create_guest_user(NewGuestUser {
                id: Uuid::new_v4().to_string(),
                username: format!("testuser{i}"),
                display_name: format!("Test {i}"),
                device_id: format!("dev{i}"),
                country_code: None, region_code: None, city_code: None,
                timezone: None, locale: None,
            }).await.unwrap();
        }
        let svc = UserService::new(u);
        let results = svc.search("testuser", 3).await.unwrap();
        assert!(results.len() <= 3);
    }

    // ── Friends ───────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn cannot_friend_self() {
        let svc = FriendService::new(friends(), users());
        let err = svc.send_request(&alice(), &alice()).await;
        assert!(matches!(err, Err(FriendError::CannotFriendSelf)));
    }

    #[tokio::test]
    async fn friend_request_lifecycle() {
        let f = friends();
        let svc = FriendService::new(f.clone(), users());

        let req = svc.send_request(&alice(), &bob()).await.unwrap();
        assert_eq!(req.status, FriendshipStatus::Pending);

        let responded = svc.respond_request(&alice(), &bob(), true).await.unwrap();
        assert_eq!(responded.status, FriendshipStatus::Accepted);
    }

    #[tokio::test]
    async fn duplicate_friend_request_returns_error() {
        let svc = FriendService::new(friends(), users());
        svc.send_request(&alice(), &bob()).await.unwrap();
        let err = svc.send_request(&alice(), &bob()).await;
        assert!(matches!(err, Err(FriendError::Duplicate)));
    }

    #[tokio::test]
    async fn reverse_pending_auto_accepts() {
        let svc = FriendService::new(friends(), users());
        // Bob sends to Alice first
        svc.send_request(&bob(), &alice()).await.unwrap();
        // Alice sends to Bob — should auto-accept Bob's request
        let result = svc.send_request(&alice(), &bob()).await.unwrap();
        assert_eq!(result.status, FriendshipStatus::Accepted);
    }

    // ── Bot seeding ───────────────────────────────────────────────────────────

    #[tokio::test]
    async fn bots_seeded_idempotently() {
        let u = users();
        let svc = BotUserService::new(u.clone());
        let first = svc.seed_defaults().await.unwrap();
        assert_eq!(first.len(), 5);
        // Second call must not fail and must return the same IDs
        let second = svc.seed_defaults().await.unwrap();
        let ids1: Vec<_> = first.iter().map(|u| &u.id).collect();
        let ids2: Vec<_> = second.iter().map(|u| &u.id).collect();
        assert_eq!(ids1, ids2);
    }

    #[tokio::test]
    async fn bot_users_are_flagged_as_bots() {
        let svc = BotUserService::new(users());
        let bots = svc.seed_defaults().await.unwrap();
        assert!(bots.iter().all(|b| b.is_bot));
    }
}
