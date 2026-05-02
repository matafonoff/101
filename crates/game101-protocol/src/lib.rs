#![allow(clippy::all)]

pub mod game101 {
    pub mod common {
        include!(concat!(env!("OUT_DIR"), "/game101.common.rs"));
    }
    pub mod error {
        include!(concat!(env!("OUT_DIR"), "/game101.error.rs"));
    }
    pub mod user {
        include!(concat!(env!("OUT_DIR"), "/game101.user.rs"));
    }
    pub mod friend {
        include!(concat!(env!("OUT_DIR"), "/game101.friend.rs"));
    }
    pub mod room {
        include!(concat!(env!("OUT_DIR"), "/game101.room.rs"));
    }
    pub mod game {
        include!(concat!(env!("OUT_DIR"), "/game101.game.rs"));
    }
    pub mod device_key {
        include!(concat!(env!("OUT_DIR"), "/game101.device_key.rs"));
    }
    pub mod envelope {
        include!(concat!(env!("OUT_DIR"), "/game101.envelope.rs"));
    }
}

pub use game101::envelope::{ClientEnvelope, ServerEnvelope, SignedClientEnvelope, SignedServerEnvelope};

mod tests;
