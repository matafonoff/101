use async_trait::async_trait;
use sqlx::PgPool;
use uuid::Uuid;

use game101_server_core::storage::{
    DeviceKeyRecord, DeviceKeyRepository, DeviceKeyStatus, FriendRepository, FriendshipRecord,
    FriendshipStatus, MatchId, MatchPlayerResult, MatchRecord, MatchRepository, NewDeviceKey,
    NewGuestUser, NewBotUser, NewMatch, NewRoom, RepositoryError, RoomId, RoomInviteRecord,
    RoomRecord, RoomRepository, RoomStatus, RoomVisibility, StatsDelta, StatisticsRepository,
    UpdateProfile, UserId, UserRecord, UserRepository,
};

// ── helpers ───────────────────────────────────────────────────────────────────

fn db_err(e: sqlx::Error) -> RepositoryError {
    let msg = e.to_string();
    if msg.contains("unique") || msg.contains("duplicate") {
        RepositoryError::Conflict(msg)
    } else {
        RepositoryError::Database(msg)
    }
}

fn device_key_status(s: &str) -> DeviceKeyStatus {
    match s {
        "rotating" => DeviceKeyStatus::Rotating,
        "rotated" => DeviceKeyStatus::Rotated,
        "revoked" => DeviceKeyStatus::Revoked,
        _ => DeviceKeyStatus::Active,
    }
}

fn parse_room_visibility(s: &str) -> RoomVisibility {
    match s {
        "private" => RoomVisibility::Private,
        _ => RoomVisibility::Public,
    }
}

fn parse_room_status(s: &str) -> RoomStatus {
    match s {
        "playing" => RoomStatus::Playing,
        "finished" => RoomStatus::Finished,
        "closed" => RoomStatus::Closed,
        _ => RoomStatus::Waiting,
    }
}

fn parse_friendship_status(s: &str) -> FriendshipStatus {
    match s {
        "accepted" => FriendshipStatus::Accepted,
        "rejected" => FriendshipStatus::Rejected,
        "cancelled" => FriendshipStatus::Cancelled,
        _ => FriendshipStatus::Pending,
    }
}

// ── DeviceKey ─────────────────────────────────────────────────────────────────

pub struct PgDeviceKeyRepository {
    pool: PgPool,
}

impl PgDeviceKeyRepository {
    pub fn new(pool: PgPool) -> Self { Self { pool } }
}

#[async_trait]
impl DeviceKeyRepository for PgDeviceKeyRepository {
    async fn create_device_key(&self, key: NewDeviceKey) -> Result<DeviceKeyRecord, RepositoryError> {
        let id = Uuid::parse_str(&key.id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let uid = Uuid::parse_str(&key.user_id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query(
            "insert into user_device_keys (id, user_id, key_id, public_key, algorithm, status) \
             values ($1, $2, $3, $4, $5, 'active')"
        )
        .bind(id).bind(uid).bind(&key.key_id).bind(&key.public_key).bind(&key.algorithm)
        .execute(&self.pool).await.map_err(db_err)?;
        Ok(DeviceKeyRecord { id: key.id, user_id: key.user_id, key_id: key.key_id,
            public_key: key.public_key, algorithm: key.algorithm, status: DeviceKeyStatus::Active })
    }

    async fn get_by_key_id(&self, key_id: &str) -> Result<Option<DeviceKeyRecord>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, user_id: Uuid, key_id: String, public_key: Vec<u8>, algorithm: String, status: String }
        let row = sqlx::query_as::<_, Row>(
            "select id, user_id, key_id, public_key, algorithm, status \
             from user_device_keys where key_id = $1"
        ).bind(key_id).fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(row.map(|r| DeviceKeyRecord {
            id: r.id.to_string(), user_id: r.user_id.to_string(), key_id: r.key_id,
            public_key: r.public_key, algorithm: r.algorithm, status: device_key_status(&r.status),
        }))
    }

    async fn list_active_by_user(&self, user_id: UserId) -> Result<Vec<DeviceKeyRecord>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, user_id: Uuid, key_id: String, public_key: Vec<u8>, algorithm: String, status: String }
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let rows = sqlx::query_as::<_, Row>(
            "select id, user_id, key_id, public_key, algorithm, status \
             from user_device_keys where user_id = $1 and status = 'active'"
        ).bind(uid).fetch_all(&self.pool).await.map_err(db_err)?;
        Ok(rows.into_iter().map(|r| DeviceKeyRecord {
            id: r.id.to_string(), user_id: r.user_id.to_string(), key_id: r.key_id,
            public_key: r.public_key, algorithm: r.algorithm, status: device_key_status(&r.status),
        }).collect())
    }

    async fn mark_last_used(&self, key_id: &str) -> Result<(), RepositoryError> {
        sqlx::query("update user_device_keys set last_used_at = now() where key_id = $1")
            .bind(key_id).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }

    async fn update_status(&self, key_id: &str, status: DeviceKeyStatus) -> Result<(), RepositoryError> {
        let ts_sql = match &status {
            DeviceKeyStatus::Rotated => "set rotated_at = now(), status = $1",
            DeviceKeyStatus::Revoked => "set revoked_at = now(), status = $1",
            _ => "set status = $1",
        };
        sqlx::query(&format!("update user_device_keys {ts_sql} where key_id = $2"))
            .bind(status.as_str()).bind(key_id).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }
}

// ── User ──────────────────────────────────────────────────────────────────────

pub struct PgUserRepository {
    pool: PgPool,
}

impl PgUserRepository {
    pub fn new(pool: PgPool) -> Self { Self { pool } }
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: Uuid,
    username: String,
    display_name: String,
    avatar_item_id: Option<Uuid>,
    timezone: String,
    is_bot: Option<bool>,
    country_code: Option<String>,
    region_code: Option<String>,
    city_code: Option<String>,
    activity_area_id: Option<Uuid>,
    locale: Option<String>,
}

impl From<UserRow> for UserRecord {
    fn from(r: UserRow) -> Self {
        UserRecord {
            id: r.id.to_string(),
            username: r.username,
            display_name: r.display_name,
            avatar_item_id: r.avatar_item_id.map(|u| u.to_string()),
            timezone: r.timezone,
            is_bot: r.is_bot.unwrap_or(false),
            country_code: r.country_code,
            region_code: r.region_code,
            city_code: r.city_code,
            activity_area_id: r.activity_area_id.map(|u| u.to_string()),
            locale: r.locale,
        }
    }
}

const SELECT_USER: &str = "
    select u.id, u.username, u.display_name, u.avatar_item_id, u.timezone,
           (b.user_id is not null) as is_bot,
           u.country_code, u.region_code, u.city_code, u.activity_area_id, u.locale
    from users u
    left join bot_users b on b.user_id = u.id
";

#[async_trait]
impl UserRepository for PgUserRepository {
    async fn create_guest_user(&self, input: NewGuestUser) -> Result<UserRecord, RepositoryError> {
        let id = Uuid::parse_str(&input.id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let tz = input.timezone.as_deref().unwrap_or("UTC");
        sqlx::query(
            "insert into users \
             (id, username, display_name, timezone, country_code, region_code, city_code, locale) \
             values ($1, $2, $3, $4, $5, $6, $7, $8)"
        )
        .bind(id).bind(&input.username).bind(&input.display_name).bind(tz)
        .bind(&input.country_code).bind(&input.region_code)
        .bind(&input.city_code).bind(&input.locale)
        .execute(&self.pool).await.map_err(db_err)?;

        // Guest auth identity using device_id as provider subject
        let auth_id = Uuid::new_v4();
        sqlx::query(
            "insert into user_auth_identities (id, user_id, provider, provider_subject) \
             values ($1, $2, 'guest_device', $3)"
        )
        .bind(auth_id).bind(id).bind(&input.device_id)
        .execute(&self.pool).await.map_err(db_err)?;

        self.get_by_id(&UserId(input.id)).await?.ok_or(RepositoryError::NotFound)
    }

    async fn create_bot_user(&self, input: NewBotUser) -> Result<UserRecord, RepositoryError> {
        let id = Uuid::parse_str(&input.id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query(
            "insert into users (id, username, display_name) values ($1, $2, $3)"
        )
        .bind(id).bind(&input.username).bind(&input.display_name)
        .execute(&self.pool).await.map_err(db_err)?;

        sqlx::query(
            "insert into bot_users (user_id, difficulty, metadata) values ($1, $2, $3)"
        )
        .bind(id).bind(&input.difficulty).bind(&input.metadata)
        .execute(&self.pool).await.map_err(db_err)?;

        self.get_by_id(&UserId(input.id)).await?.ok_or(RepositoryError::NotFound)
    }

    async fn get_by_id(&self, user_id: &UserId) -> Result<Option<UserRecord>, RepositoryError> {
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let row = sqlx::query_as::<_, UserRow>(&format!("{SELECT_USER} where u.id = $1"))
            .bind(uid).fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(row.map(UserRecord::from))
    }

    async fn get_by_auth_identity(&self, provider: &str, subject: &str) -> Result<Option<UserRecord>, RepositoryError> {
        let row = sqlx::query_as::<_, UserRow>(
            &format!("{SELECT_USER} \
             join user_auth_identities ai on ai.user_id = u.id \
             where ai.provider = $1 and ai.provider_subject = $2")
        )
        .bind(provider).bind(subject)
        .fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(row.map(UserRecord::from))
    }

    async fn search(&self, query: &str, limit: i64) -> Result<Vec<UserRecord>, RepositoryError> {
        let pattern = format!("%{}%", query.to_lowercase());
        let rows = sqlx::query_as::<_, UserRow>(
            &format!("{SELECT_USER} \
             where lower(u.username) like $1 or lower(u.display_name) like $1 \
             order by u.username limit $2")
        )
        .bind(pattern).bind(limit)
        .fetch_all(&self.pool).await.map_err(db_err)?;
        Ok(rows.into_iter().map(UserRecord::from).collect())
    }

    async fn update_profile(&self, user_id: &UserId, update: UpdateProfile) -> Result<UserRecord, RepositoryError> {
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        if let Some(dn) = &update.display_name {
            sqlx::query("update users set display_name = $1, updated_at = now() where id = $2")
                .bind(dn).bind(uid).execute(&self.pool).await.map_err(db_err)?;
        }
        if let Some(tz) = &update.timezone {
            sqlx::query("update users set timezone = $1, updated_at = now() where id = $2")
                .bind(tz).bind(uid).execute(&self.pool).await.map_err(db_err)?;
        }
        if let Some(av) = &update.avatar_item_id {
            let av_uuid = Uuid::parse_str(av).map_err(|e| RepositoryError::Database(e.to_string()))?;
            sqlx::query("update users set avatar_item_id = $1, updated_at = now() where id = $2")
                .bind(av_uuid).bind(uid).execute(&self.pool).await.map_err(db_err)?;
        }
        self.get_by_id(user_id).await?.ok_or(RepositoryError::NotFound)
    }

    async fn touch_last_login(&self, user_id: &UserId) -> Result<(), RepositoryError> {
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query("update users set last_login_at = now(), updated_at = now() where id = $1")
            .bind(uid).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }
}

// ── Friend ────────────────────────────────────────────────────────────────────

pub struct PgFriendRepository {
    pool: PgPool,
}

impl PgFriendRepository {
    pub fn new(pool: PgPool) -> Self { Self { pool } }
}

#[async_trait]
impl FriendRepository for PgFriendRepository {
    async fn send_request(&self, requester: &UserId, addressee: &UserId) -> Result<FriendshipRecord, RepositoryError> {
        let id = Uuid::new_v4();
        let rid = Uuid::parse_str(&requester.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let aid = Uuid::parse_str(&addressee.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query(
            "insert into friendships (id, requester_id, addressee_id, status) values ($1, $2, $3, 'pending')"
        )
        .bind(id).bind(rid).bind(aid).execute(&self.pool).await.map_err(db_err)?;
        Ok(FriendshipRecord {
            id: id.to_string(),
            requester_id: requester.0.clone(),
            addressee_id: addressee.0.clone(),
            status: FriendshipStatus::Pending,
        })
    }

    async fn respond_request(&self, friendship_id: &str, status: FriendshipStatus) -> Result<FriendshipRecord, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, requester_id: Uuid, addressee_id: Uuid, status: String }
        let fid = Uuid::parse_str(friendship_id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query("update friendships set status = $1, updated_at = now() where id = $2")
            .bind(status.as_str()).bind(fid).execute(&self.pool).await.map_err(db_err)?;
        let row = sqlx::query_as::<_, Row>(
            "select id, requester_id, addressee_id, status from friendships where id = $1"
        ).bind(fid).fetch_optional(&self.pool).await.map_err(db_err)?
            .ok_or(RepositoryError::NotFound)?;
        Ok(FriendshipRecord {
            id: row.id.to_string(),
            requester_id: row.requester_id.to_string(),
            addressee_id: row.addressee_id.to_string(),
            status: parse_friendship_status(&row.status),
        })
    }

    async fn list_friends(&self, user_id: &UserId) -> Result<Vec<UserRecord>, RepositoryError> {
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let rows = sqlx::query_as::<_, UserRow>(
            &format!("{SELECT_USER} \
             join friendships f on (f.requester_id = $1 and f.addressee_id = u.id) \
                                 or (f.addressee_id = $1 and f.requester_id = u.id) \
             where f.status = 'accepted' and u.id != $1")
        )
        .bind(uid).fetch_all(&self.pool).await.map_err(db_err)?;
        Ok(rows.into_iter().map(UserRecord::from).collect())
    }

    async fn list_incoming_requests(&self, user_id: &UserId) -> Result<Vec<FriendshipRecord>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, requester_id: Uuid, addressee_id: Uuid, status: String }
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let rows = sqlx::query_as::<_, Row>(
            "select id, requester_id, addressee_id, status from friendships \
             where addressee_id = $1 and status = 'pending'"
        ).bind(uid).fetch_all(&self.pool).await.map_err(db_err)?;
        Ok(rows.into_iter().map(|r| FriendshipRecord {
            id: r.id.to_string(), requester_id: r.requester_id.to_string(),
            addressee_id: r.addressee_id.to_string(), status: parse_friendship_status(&r.status),
        }).collect())
    }

    async fn list_outgoing_requests(&self, user_id: &UserId) -> Result<Vec<FriendshipRecord>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, requester_id: Uuid, addressee_id: Uuid, status: String }
        let uid = Uuid::parse_str(&user_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let rows = sqlx::query_as::<_, Row>(
            "select id, requester_id, addressee_id, status from friendships \
             where requester_id = $1 and status = 'pending'"
        ).bind(uid).fetch_all(&self.pool).await.map_err(db_err)?;
        Ok(rows.into_iter().map(|r| FriendshipRecord {
            id: r.id.to_string(), requester_id: r.requester_id.to_string(),
            addressee_id: r.addressee_id.to_string(), status: parse_friendship_status(&r.status),
        }).collect())
    }

    async fn find_request_between(&self, a: &UserId, b: &UserId) -> Result<Option<FriendshipRecord>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, requester_id: Uuid, addressee_id: Uuid, status: String }
        let aid = Uuid::parse_str(&a.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let bid = Uuid::parse_str(&b.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let row = sqlx::query_as::<_, Row>(
            "select id, requester_id, addressee_id, status from friendships \
             where (requester_id = $1 and addressee_id = $2) \
                or (requester_id = $2 and addressee_id = $1) \
             order by created_at desc limit 1"
        ).bind(aid).bind(bid).fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(row.map(|r| FriendshipRecord {
            id: r.id.to_string(), requester_id: r.requester_id.to_string(),
            addressee_id: r.addressee_id.to_string(), status: parse_friendship_status(&r.status),
        }))
    }
}

// ── Room ──────────────────────────────────────────────────────────────────────

pub struct PgRoomRepository {
    pool: PgPool,
}

impl PgRoomRepository {
    pub fn new(pool: PgPool) -> Self { Self { pool } }
}

#[derive(sqlx::FromRow)]
struct RoomRow {
    id: Uuid,
    owner_user_id: Uuid,
    title: String,
    visibility: String,
    max_players: i32,
    has_password: bool,
    status: String,
    allow_spectators: bool,
    allow_mid_game_join: bool,
    activity_area_id: Option<Uuid>,
    country_code: Option<String>,
    region_code: Option<String>,
    city_code: Option<String>,
    timezone: Option<String>,
}

impl From<RoomRow> for RoomRecord {
    fn from(r: RoomRow) -> Self {
        RoomRecord {
            id: r.id.to_string(),
            owner_user_id: r.owner_user_id.to_string(),
            title: r.title,
            visibility: parse_room_visibility(&r.visibility),
            max_players: r.max_players,
            has_password: r.has_password,
            status: parse_room_status(&r.status),
            allow_spectators: r.allow_spectators,
            allow_mid_game_join: r.allow_mid_game_join,
            activity_area_id: r.activity_area_id.map(|u| u.to_string()),
            country_code: r.country_code,
            region_code: r.region_code,
            city_code: r.city_code,
            timezone: r.timezone,
        }
    }
}

#[async_trait]
impl RoomRepository for PgRoomRepository {
    async fn create_room(&self, input: NewRoom) -> Result<RoomRecord, RepositoryError> {
        let id = Uuid::parse_str(&input.id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let owner = Uuid::parse_str(&input.owner_user_id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let has_pw = input.password_hash.is_some();
        let area_id = input.activity_area_id.as_deref()
            .map(|s| Uuid::parse_str(s))
            .transpose().map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query(
            "insert into rooms \
             (id, owner_user_id, title, visibility, max_players, has_password, password_hash, status, \
              allow_spectators, allow_mid_game_join, activity_area_id, country_code, region_code, city_code, timezone) \
             values ($1, $2, $3, $4, $5, $6, $7, 'waiting', $8, $9, $10, $11, $12, $13, $14)"
        )
        .bind(id).bind(owner).bind(&input.title).bind(input.visibility.as_str())
        .bind(input.max_players).bind(has_pw).bind(&input.password_hash)
        .bind(input.allow_spectators).bind(input.allow_mid_game_join)
        .bind(area_id).bind(&input.country_code).bind(&input.region_code)
        .bind(&input.city_code).bind(&input.timezone)
        .execute(&self.pool).await.map_err(db_err)?;
        self.get_room(&RoomId(input.id)).await?.ok_or(RepositoryError::NotFound)
    }

    async fn get_room(&self, room_id: &RoomId) -> Result<Option<RoomRecord>, RepositoryError> {
        let rid = Uuid::parse_str(&room_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let row = sqlx::query_as::<_, RoomRow>(
            "select id, owner_user_id, title, visibility, max_players, has_password, status, \
             allow_spectators, allow_mid_game_join, activity_area_id, \
             country_code, region_code, city_code, timezone from rooms where id = $1"
        ).bind(rid).fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(row.map(RoomRecord::from))
    }

    async fn list_public_rooms(&self, limit: i64, offset: i64) -> Result<Vec<RoomRecord>, RepositoryError> {
        let rows = sqlx::query_as::<_, RoomRow>(
            "select id, owner_user_id, title, visibility, max_players, has_password, status, \
             allow_spectators, allow_mid_game_join, activity_area_id, \
             country_code, region_code, city_code, timezone \
             from rooms where visibility = 'public' and status in ('waiting', 'playing') \
             order by created_at desc limit $1 offset $2"
        ).bind(limit).bind(offset).fetch_all(&self.pool).await.map_err(db_err)?;
        Ok(rows.into_iter().map(RoomRecord::from).collect())
    }

    async fn update_room_status(&self, room_id: &RoomId, status: RoomStatus) -> Result<(), RepositoryError> {
        let rid = Uuid::parse_str(&room_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query("update rooms set status = $1, updated_at = now() where id = $2")
            .bind(status.as_str()).bind(rid).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }

    async fn create_invite(&self, room_id: &RoomId, token_hash: &str) -> Result<RoomInviteRecord, RepositoryError> {
        let id = Uuid::new_v4();
        let rid = Uuid::parse_str(&room_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query("insert into room_invites (id, room_id, token_hash) values ($1, $2, $3)")
            .bind(id).bind(rid).bind(token_hash).execute(&self.pool).await.map_err(db_err)?;
        Ok(RoomInviteRecord { id: id.to_string(), room_id: room_id.0.clone(), token_hash: token_hash.to_owned() })
    }

    async fn find_invite_by_hash(&self, token_hash: &str) -> Result<Option<RoomInviteRecord>, RepositoryError> {
        #[derive(sqlx::FromRow)]
        struct Row { id: Uuid, room_id: Uuid, token_hash: String }
        let row = sqlx::query_as::<_, Row>(
            "select id, room_id, token_hash from room_invites where token_hash = $1"
        ).bind(token_hash).fetch_optional(&self.pool).await.map_err(db_err)?;
        Ok(row.map(|r| RoomInviteRecord {
            id: r.id.to_string(), room_id: r.room_id.to_string(), token_hash: r.token_hash,
        }))
    }
}

// ── Match ─────────────────────────────────────────────────────────────────────

pub struct PgMatchRepository {
    pool: PgPool,
}

impl PgMatchRepository {
    pub fn new(pool: PgPool) -> Self { Self { pool } }
}

#[async_trait]
impl MatchRepository for PgMatchRepository {
    async fn create_match(&self, input: NewMatch) -> Result<MatchRecord, RepositoryError> {
        let id = Uuid::parse_str(&input.id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        let rid = Uuid::parse_str(&input.room_id).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query(
            "insert into matches (id, room_id, started_at, status) values ($1, $2, now(), 'running')"
        ).bind(id).bind(rid).execute(&self.pool).await.map_err(db_err)?;
        Ok(MatchRecord { id: input.id, room_id: input.room_id, status: "running".into() })
    }

    async fn finish_match(&self, match_id: &MatchId) -> Result<(), RepositoryError> {
        let id = Uuid::parse_str(&match_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        sqlx::query("update matches set status = 'finished', finished_at = now() where id = $1")
            .bind(id).execute(&self.pool).await.map_err(db_err)?;
        Ok(())
    }

    async fn save_match_players(&self, match_id: &MatchId, players: Vec<MatchPlayerResult>) -> Result<(), RepositoryError> {
        let mid = Uuid::parse_str(&match_id.0).map_err(|e| RepositoryError::Database(e.to_string()))?;
        for p in players {
            let uid = Uuid::parse_str(&p.user_id).map_err(|e| RepositoryError::Database(e.to_string()))?;
            sqlx::query(
                "insert into match_players (match_id, user_id, seat_index, is_bot, final_place, final_score) \
                 values ($1, $2, $3, $4, $5, $6) \
                 on conflict (match_id, user_id) do update set \
                   final_place = excluded.final_place, final_score = excluded.final_score"
            )
            .bind(mid).bind(uid).bind(p.seat_index).bind(p.is_bot)
            .bind(p.final_place).bind(p.final_score)
            .execute(&self.pool).await.map_err(db_err)?;
        }
        Ok(())
    }
}

// ── Statistics ────────────────────────────────────────────────────────────────

pub struct PgStatisticsRepository {
    pool: PgPool,
}

impl PgStatisticsRepository {
    pub fn new(pool: PgPool) -> Self { Self { pool } }
}

#[async_trait]
impl StatisticsRepository for PgStatisticsRepository {
    async fn apply_match_result(&self, deltas: Vec<StatsDelta>) -> Result<(), RepositoryError> {
        for d in deltas {
            let uid = Uuid::parse_str(&d.user_id).map_err(|e| RepositoryError::Database(e.to_string()))?;
            sqlx::query(
                "insert into player_statistics (user_id, games_played, games_won, rounds_played, total_score_delta) \
                 values ($1, $2, $3, $4, $5) \
                 on conflict (user_id) do update set \
                   games_played = player_statistics.games_played + excluded.games_played, \
                   games_won = player_statistics.games_won + excluded.games_won, \
                   rounds_played = player_statistics.rounds_played + excluded.rounds_played, \
                   total_score_delta = player_statistics.total_score_delta + excluded.total_score_delta, \
                   updated_at = now()"
            )
            .bind(uid).bind(d.games_played).bind(d.games_won).bind(d.rounds_played).bind(d.score_delta)
            .execute(&self.pool).await.map_err(db_err)?;
        }
        Ok(())
    }
}
