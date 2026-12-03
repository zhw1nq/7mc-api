# 7mc-api Rules

Stack: Rust Edition 2024, Axum 0.8, SQLx (MySQL), Fred (Redis), Utoipa, Garde.

## Agent Workflow
- Only work on the exact files and scope requested; do not read or edit unrelated files. If unclear, ask immediately.
- Ask before adding/installing crates or checking the environment.
- Do not run lint checks (`cargo clippy`, `cargo fmt --check`) unless asked.
- Wrap all shell commands: `bash -c "<cmd> > cmd-output.txt 2>&1"`, then read `cmd-output.txt`.

## Architecture
- Crate layout: `src/lib.rs` exports app modules & `run()`; `src/main.rs` is a thin entrypoint; `tests/` holds integration tests.
- Handlers return `Result<ApiJson<T>, AppError>`. Never construct ad-hoc JSON responses.
- Layers: `src/infra/` -> `src/web/` -> `src/features/<domain>/` -> `src/routes/`.
- `src/infra/` holds infra & shared state (`config`, `logger`, `db`, `redis`, `http`, `state`) and must never import `web/`, `features/`, or `routes/`.
- `src/web/` holds shared HTTP contracts (`response`, `error`, `extractors`, `middleware`, `auth`, `rate_limit`) and must never import `features/` or `routes/`.
- `src/features/<domain>/` uses vertical slices and creates only the files that domain needs (`dto.rs`, `handler.rs`, `service.rs`; add `model.rs` + `repo.rs` for DB domains, `client.rs` for external APIs). Never query another domain's tables directly; call its service.
- `src/routes/` binds routers, OpenAPI, and auth layers only (`public.rs` `/v2/`, `internal.rs` `/internal/`, `server.rs` `/server/`); no business logic.
- Schema changes go in `migrations/*.sql` only; never alter schema at runtime.
- Load and validate env once in `AppConfig` at startup; never call `std::env::var` in features.
- Protected handlers must take an auth extractor (`RequireServerKey`, `RequireAdmin`, `RequireApiKey`).
- `unsafe_code = "forbid"` in `Cargo.toml`.

## Code & Data
- Language: English for code, identifiers, docs, and commits.
- Naming: repo/git `7mc-api`, full server name `7-Màu Community`, short name `7-Màu` (`7mc` / `7MC`). `zsnx` no longer exists and all `7gc`/`7GC` must be `7mc`/`7MC` (including `7mc:` Redis prefix and `7mc-bridge` JWT issuer; no unaccented/old forms).
- Redis: Always requires password authentication (`REDIS_URL=redis://:<password>@<host>:<port>/<db>`); never assume passwordless Redis.
- Identifiers: `snake_case` files/modules/fns/vars/columns, `PascalCase` types, `SCREAMING_SNAKE_CASE` consts.
- Zero comments (`//`, `/* */`, `///`, TODO) in any code or config file (RS, TOML, JSON, SQL).
- No mock or random data (`rand`, fake structs); return `None`, `vec![]`, or `0`.
- No hardcoded fallback values (`.unwrap_or(...)`, `.unwrap_or_else(...)`) for missing config, secrets, or upstream fields.
- Validate inputs with `garde::Validate` + `axum_valid::Valid`.
- Document DTOs and endpoints with `utoipa::ToSchema` and `#[utoipa::path]`.

## Git & Commits
- Format: `<type>(<scope>): <subject>` (types: `feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert`).
- Lowercase imperative subject <= 100 chars, no trailing period, blank line before body, body <= 200 chars/line.
- Atomic commits by scope (1 logical endpoint/module/fix per commit, never bundle unrelated changes), max 10 commits per push.
- Release & tag per feature/fix group rather than bundling many features into a single tag.
- Local hooks: `git config core.hooksPath .githooks`.

## commit-now
1. Run `bash -c "git status -uall > cmd-output.txt 2>&1"` and read `cmd-output.txt`.
2. Split uncommitted files atomically by scope; never merge separate requested commits into one.
3. Stage and commit each scope cleanly (no `--no-verify`), max 10 commits per batch.
4. Every version bump MUST update `Cargo.lock` (e.g. `cargo check` or `cargo update -w`), stage both `Cargo.toml` and `Cargo.lock` in that commit (`chore(release): bump version to X.Y.Z`), and immediately create annotated tag `vX.Y.Z` on that exact commit; never skip or jump tag numbers.
5. Push branch and all tags (`git push origin <branch> --follow-tags` or `git push origin --tags`) so every bumped version is tagged on remote, and verify `git status`.
6. Remove temporary `cmd-output.txt` if untracked before finishing.
