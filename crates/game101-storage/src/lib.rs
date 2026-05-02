pub mod repositories;

pub use repositories::{
    PgDeviceKeyRepository, PgFriendRepository, PgMatchRepository,
    PgRoomRepository, PgStatisticsRepository, PgUserRepository,
};

/// Static migrator covering all game101-storage migrations.
/// Use in integration tests: `#[sqlx::test(migrator = "game101_storage::MIGRATOR")]`
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();
