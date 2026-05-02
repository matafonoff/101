# Docker server builds (`game101-server`)

This note is a quick operational guide for both developers and coding agents.
Use it when working on local backend iteration speed.

## Build targets

The root `Dockerfile` has two runtime targets for `apps/game101-server`:

- `runtime` (default): production-like image built from `cargo build --release`.
- `runtime-dev`: local fast-iteration image built from `cargo build` (debug).

`docker-compose.yml` selects target via:

- `GAME101_DOCKER_TARGET=runtime` (default if unset)
- `GAME101_DOCKER_TARGET=runtime-dev`

## Fast local loop

Use this during backend development:

```bash
GAME101_DOCKER_TARGET=runtime-dev docker compose up --build
```

After the first build, prefer `docker compose up` (without `--build`) until
code or Docker inputs actually change.

## Production-like local run

Use this when validating release behavior/perf:

```bash
GAME101_DOCKER_TARGET=runtime docker compose up --build
```

## Why rebuilds are faster now

- `Dockerfile` uses BuildKit cache mounts for:
  - `/usr/local/cargo/registry`
  - `/usr/local/cargo/git/db`
  - `/app/target`
- `.dockerignore` excludes Angular app sources from server image context so
  frontend-only edits do not invalidate server image layers.

## When cache invalidates

Expect heavier rebuilds when one of these changes:

- `Cargo.toml` / `Cargo.lock` (dependency graph)
- server Rust code under `apps/game101-server` or dependent `crates/*`
- `Dockerfile` or `.dockerignore`

Frontend-only changes under `apps/mobile-tauri/src` should not trigger server
recompilation for the Docker image.

## Commands cheat sheet

```bash
# Fast dev target (debug)
GAME101_DOCKER_TARGET=runtime-dev docker compose up --build

# Rebuild only server image
GAME101_DOCKER_TARGET=runtime-dev docker compose build game101-server

# Start stack without rebuild
docker compose up

# Production-like release target
GAME101_DOCKER_TARGET=runtime docker compose up --build
```
