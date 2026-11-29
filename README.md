# 7mc-api

High-performance Rust backend for 7Mau CS2 game servers and web portal integrations.

## Stack

- **Runtime & Web**: Rust Edition 2024, `tokio`, `axum` 0.8 (`ws`), `socketioxide`, `tower`, `tower-http`, `tower_governor`
- **Performance**: `mimalloc`, `sonic-rs` (SIMD JSON), LTO release profile
- **Data & Cache**: `sqlx` (MySQL, `rustls`), `fred` (Redis), `moka` (L1 cache)
- **Docs & Validation**: `utoipa`, `utoipa-axum`, `utoipa-swagger-ui`, `utoipa-scalar`, `garde`, `axum-valid`
- **Auth & Telemetry**: `jsonwebtoken`, `argon2`, `sha2`, `subtle`, `reqwest`, `twilight-gateway`, `tracing`

## Verification

```bash
cargo check
cargo fmt --check
cargo clippy --all-targets
```
