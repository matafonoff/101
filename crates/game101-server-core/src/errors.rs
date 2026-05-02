use thiserror::Error;

use crate::storage::RepositoryError;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("device ID must not be empty")]
    EmptyDeviceId,
    #[error("bot accounts cannot authenticate")]
    BotCannotAuthenticate,
    #[error("failed to persist user: {0}")]
    Persist(#[from] RepositoryError),
    #[error("failed to store session: {0}")]
    Session(String),
}

#[derive(Debug, Error)]
pub enum UserError {
    #[error("search query too short (minimum 2 characters)")]
    QueryTooShort,
    #[error("repository error: {0}")]
    Repo(#[from] RepositoryError),
}

#[derive(Debug, Error)]
pub enum FriendError {
    #[error("cannot send friend request to yourself")]
    CannotFriendSelf,
    #[error("friend request already exists")]
    Duplicate,
    #[error("friend request not found")]
    NotFound,
    #[error("invalid response value")]
    InvalidResponse,
    #[error("repository error: {0}")]
    Repo(#[from] RepositoryError),
}

#[derive(Debug, Error)]
pub enum BotSeedError {
    #[error("repository error: {0}")]
    Repo(#[from] RepositoryError),
}
