# syntax=docker/dockerfile:1.7
#
# ── Stage 1: dependency caching (cargo-chef) ─────────────────────────────────
FROM rust:1.88-slim-bookworm AS chef

RUN apt-get update && apt-get install -y --no-install-recommends \
    protobuf-compiler \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

RUN cargo install cargo-chef --locked

WORKDIR /app

# ── Stage 2: resolve dependency recipe ───────────────────────────────────────
FROM chef AS planner

COPY . .
# Scope to the server binary so the recipe does not pull unrelated build deps.
# Cache mounts match cook/build: without them, every invalid COPY re-downloads
# the registry and rebuilds build scripts (often 5–15+ minutes in Docker Desktop).
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git/db,sharing=locked \
    --mount=type=cache,target=/app/target,sharing=locked \
    cargo chef prepare --recipe-path recipe.json --bin game101-server

# ── Stage 3: build dependencies (cached layer) ───────────────────────────────
FROM chef AS builder

COPY --from=planner /app/recipe.json recipe.json

RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git/db,sharing=locked \
    --mount=type=cache,target=/app/target,sharing=locked \
    cargo chef cook --release --recipe-path recipe.json --bin game101-server

# Now copy source and do the real build.
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git/db,sharing=locked \
    --mount=type=cache,target=/app/target,sharing=locked \
    cargo build --release --bin game101-server \
    && cp /app/target/release/game101-server /app/game101-server

# ── Stage 4: debug build for fast local dev ──────────────────────────────────
FROM chef AS builder-dev

COPY --from=planner /app/recipe.json recipe.json

RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git/db,sharing=locked \
    --mount=type=cache,target=/app/target,sharing=locked \
    cargo chef cook --recipe-path recipe.json --bin game101-server

COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git/db,sharing=locked \
    --mount=type=cache,target=/app/target,sharing=locked \
    cargo build --bin game101-server \
    && cp /app/target/debug/game101-server /app/game101-server-dev

# ── Stage 5: minimal runtime base ────────────────────────────────────────────
FROM debian:bookworm-slim AS runtime-base

RUN apt-get update && apt-get install -y --no-install-recommends \
    libssl3 \
    ca-certificates \
    wget \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# ── Stage 6: runtime image for fast local dev ────────────────────────────────
FROM runtime-base AS runtime-dev

COPY --from=builder-dev /app/game101-server-dev /usr/local/bin/game101-server

# Zenoh peer/router TCP endpoint.
EXPOSE 7447
# HTTP GET /health and /live (orchestration).
EXPOSE 8090

ENTRYPOINT ["game101-server"]

# ── Stage 7: runtime image for production-like builds ────────────────────────
FROM runtime-base AS runtime

COPY --from=builder /app/game101-server /usr/local/bin/game101-server

# Zenoh peer/router TCP endpoint.
EXPOSE 7447
# HTTP GET /health and /live (orchestration).
EXPOSE 8090

ENTRYPOINT ["game101-server"]
