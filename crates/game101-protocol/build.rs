fn main() {
    prost_build::compile_protos(
        &[
            "proto/game101/common.proto",
            "proto/game101/error.proto",
            "proto/game101/user.proto",
            "proto/game101/friend.proto",
            "proto/game101/room.proto",
            "proto/game101/game.proto",
            "proto/game101/device_key.proto",
            "proto/game101/envelope.proto",
        ],
        &["proto/"],
    )
    .expect("prost_build failed");
}
