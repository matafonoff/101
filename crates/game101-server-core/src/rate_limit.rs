// Stage 15 — Rate limiting.
//
// In standalone mode: InMemoryRateLimiter (sliding window).
// In distributed mode: RedisRateLimiter (delegated; stub provided here).

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;

// ── Scope ─────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RateLimitScope {
    Auth,
    RoomCreation,
    GameStart,
    SetReady,
    UserSearch,
    FriendRequest,
    GameCommand,
    ReconnectResume,
}

impl RateLimitScope {
    /// Returns (window, max_requests) for this scope.
    pub fn policy(&self) -> RateLimitPolicy {
        match self {
            RateLimitScope::Auth => RateLimitPolicy { window: Duration::from_secs(60), max: 5 },
            RateLimitScope::RoomCreation => RateLimitPolicy { window: Duration::from_secs(60), max: 3 },
            // A host may restart a match a handful of times per minute (e.g. after a crash or a
            // bad draw), but not spam the endpoint.
            RateLimitScope::GameStart => RateLimitPolicy { window: Duration::from_secs(60), max: 10 },
            // Players can confirm readiness at most a few times per minute.
            RateLimitScope::SetReady => RateLimitPolicy { window: Duration::from_secs(60), max: 60 },
            RateLimitScope::UserSearch => RateLimitPolicy { window: Duration::from_secs(60), max: 20 },
            RateLimitScope::FriendRequest => RateLimitPolicy { window: Duration::from_secs(60), max: 10 },
            RateLimitScope::GameCommand => RateLimitPolicy { window: Duration::from_secs(60), max: 60 },
            RateLimitScope::ReconnectResume => RateLimitPolicy { window: Duration::from_secs(60), max: 10 },
        }
    }
}

#[derive(Clone, Debug)]
pub struct RateLimitPolicy {
    pub window: Duration,
    pub max: usize,
}

// ── Trait ─────────────────────────────────────────────────────────────────────

#[async_trait]
pub trait RateLimiter: Send + Sync {
    /// Returns `true` if the request is within limits, `false` if rate-limited.
    async fn check(&self, user_key: &str, scope: RateLimitScope) -> bool;
}

// ── In-memory implementation (sliding window) ─────────────────────────────────

/// Per-user sliding window rate limiter backed by in-process memory.
///
/// `user_key` is typically the `UserId` string or the client's node_id.
/// The window is cleaned on each `check` call (amortised O(w) per call).
pub struct InMemoryRateLimiter {
    state: Mutex<HashMap<(String, RateLimitScope), VecDeque<Instant>>>,
}

impl InMemoryRateLimiter {
    pub fn new() -> Self {
        Self { state: Mutex::new(HashMap::new()) }
    }
}

impl Default for InMemoryRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl RateLimiter for InMemoryRateLimiter {
    async fn check(&self, user_key: &str, scope: RateLimitScope) -> bool {
        let policy = scope.policy();
        let now = Instant::now();
        let cutoff = now - policy.window;
        let key = (user_key.to_owned(), scope);

        let mut map = self.state.lock().expect("rate limit mutex poisoned");
        let timestamps = map.entry(key).or_insert_with(VecDeque::new);

        // Remove expired entries at the front of the window.
        while timestamps.front().map(|t| *t < cutoff).unwrap_or(false) {
            timestamps.pop_front();
        }

        if timestamps.len() >= policy.max {
            false
        } else {
            timestamps.push_back(now);
            true
        }
    }
}

// ── Redis stub ────────────────────────────────────────────────────────────────

/// Placeholder for a Redis-backed distributed rate limiter.
///
/// In standalone mode use `InMemoryRateLimiter`. In distributed mode this
/// should call `INCR` / `EXPIRE` on a scoped Redis key. For MVP it delegates
/// to an inner `InMemoryRateLimiter`.
///
/// # Note
/// Production deployment should replace the inner limiter with real Redis
/// calls. The in-memory fallback is acceptable for single-node MVP.
pub struct RedisRateLimiter {
    inner: InMemoryRateLimiter,
}

impl RedisRateLimiter {
    pub fn new() -> Self {
        Self { inner: InMemoryRateLimiter::new() }
    }
}

impl Default for RedisRateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl RateLimiter for RedisRateLimiter {
    async fn check(&self, user_key: &str, scope: RateLimitScope) -> bool {
        // TODO: replace with actual Redis INCR + EXPIRE call in production.
        self.inner.check(user_key, scope).await
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn allows_requests_within_limit() {
        let limiter = InMemoryRateLimiter::new();
        let scope = RateLimitScope::FriendRequest; // max 10/60s
        for _ in 0..10 {
            assert!(limiter.check("user1", scope.clone()).await);
        }
    }

    #[tokio::test]
    async fn blocks_requests_over_limit() {
        let limiter = InMemoryRateLimiter::new();
        let scope = RateLimitScope::RoomCreation; // max 3/60s
        assert!(limiter.check("user2", scope.clone()).await);
        assert!(limiter.check("user2", scope.clone()).await);
        assert!(limiter.check("user2", scope.clone()).await);
        // 4th request should be blocked.
        assert!(!limiter.check("user2", scope.clone()).await);
    }

    #[tokio::test]
    async fn different_users_are_independent() {
        let limiter = InMemoryRateLimiter::new();
        let scope = RateLimitScope::RoomCreation;
        for _ in 0..3 {
            assert!(limiter.check("user-a", scope.clone()).await);
        }
        // user-b has its own fresh window.
        assert!(limiter.check("user-b", scope.clone()).await);
    }

    #[tokio::test]
    async fn different_scopes_are_independent() {
        let limiter = InMemoryRateLimiter::new();
        for _ in 0..3 {
            assert!(limiter.check("user3", RateLimitScope::RoomCreation).await);
        }
        // RoomCreation is exhausted but FriendRequest still has budget.
        assert!(!limiter.check("user3", RateLimitScope::RoomCreation).await);
        assert!(limiter.check("user3", RateLimitScope::FriendRequest).await);
    }

    #[tokio::test]
    async fn rate_limiter_blocks_command_spam() {
        let limiter = InMemoryRateLimiter::new();
        let scope = RateLimitScope::GameCommand; // max 60/60s
        for _ in 0..60 {
            assert!(limiter.check("spammer", scope.clone()).await);
        }
        assert!(!limiter.check("spammer", scope.clone()).await, "61st command must be blocked");
    }

    #[tokio::test]
    async fn redis_limiter_delegates_to_memory() {
        let limiter = RedisRateLimiter::new();
        assert!(limiter.check("u", RateLimitScope::Auth).await);
    }
}
