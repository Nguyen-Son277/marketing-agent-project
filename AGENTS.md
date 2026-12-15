# Repository Guidelines

## Project Structure

This hybrid Rust + TypeScript monorepo contains:
- **Rust Backend (`Cargo.toml`, `crates/`):** 9-crate Cargo workspace powered by Axum 0.8, Tokio, and bundled SQLite (`rusqlite`):
  - `crates/ma-core` — shared config, domain constants, crypto utilities, i18n messages, and error taxonomy.
  - `crates/ma-db` — SQLite WAL connection management, append-only migrations (including `0031_drop_daily_reports`), `SecretBox` AES-256-GCM encryption, password hashing, vector utilities, and tenant-scoped repositories.
  - `crates/ma-seed` — idempotent seeding for the 11 built-in agents, 38 skills (embedding `seed/seo-skills/*/SKILL.md`), and demo company workspaces.
  - `crates/ma-llm` — OpenAI-compatible and Anthropic streaming/JSON adapters, model chain router, and cost metering.
  - `crates/ma-kb` — Markdown frontmatter/chunking, embedding providers, RRF hybrid retrieval with pre-ranking ACL filtering, document text extraction, and background classification worker.
  - `crates/ma-tools` — SSRF guard, tool registry, SMTP TLS client, WordPress worker, CampaignLoop policy/CSV/worker, outbound MCP client, and browser-worker HTTP client.
  - `crates/ma-runtime` — agent system prompt builder, context compaction, and async model/tool execution loop with budget guards and key failover.
  - `crates/ma-orchestrator` — `EventBus`, 6-field `BriefGate`, Markdown plan parser + DAG validation, parallel dispatcher, `ReviewGate`, and 7-section `Reporter`.
  - `crates/ma-server` — Axum HTTP/SSE API server, session/tenancy middleware, 3D AI Office and versioned Skills services, static SPA fallback, and `marketing-agent` CLI (`serve`, `seed`, `grant-admin`, `kb-index`).
- **Web Frontend & Sidecar (`apps/`, `packages/`):**
  - `apps/web` — React/Vite TypeScript SPA client (static assets in `apps/web/public/`).
  - `apps/browser-worker` — Playwright-based browser automation sidecar.
  - `packages/shared` — browser-safe shared TypeScript types, Zod schemas, office constants, and API contracts.
  - `packages/i18n` — Vietnamese/English UI translation catalogs and i18next helpers.
- **Assets & Docs:** Built-in SEO skill definitions live in `seed/seo-skills/`; WordPress integration plugin lives in `plugins/`; operational and architecture documentation lives in `docs/`. The legacy `daily-reports` feature has been retired and its database tables are dropped by migration `0031_drop_daily_reports`.

## Build, Test, and Development

Use Rust 1.85+ (Cargo) alongside Node.js 22+ and pnpm 11.
- Install JS dependencies: `pnpm install --store-dir .pnpm-store`
- Local development (two terminals): `pnpm dev:server` (runs `cargo run -p ma-server -- serve`) and `pnpm dev:web`
- TypeScript checks: `pnpm typecheck`
- Frontend & shared tests (Vitest): `pnpm test:web` (or `pnpm test:watch`)
- Rust backend checks & tests: `cargo test --workspace` (or `pnpm test:rust`), `cargo clippy --workspace --all-targets -- -D warnings`, `cargo doc --workspace --no-deps`
- Full test suite: `pnpm test`
- Production build: `pnpm build` (builds `apps/web/dist` and `target/release/marketing-agent`)
- Real WordPress fixture (optional, requires Docker): see `tests/wordpress/run-fixture.sh`.

## Coding Style

- **English identifiers & documentation:** Use clear, descriptive English names for files, modules, structs, functions, React components, props, and variables. Document public APIs with Rustdoc (`//!`, `///`) in Rust crates and JSDoc (`/** ... */`) in TypeScript files. User-facing Vietnamese/English UI copy belongs in `packages/i18n` catalogs.
- **Rust:** Follow idiomatic Rust (`rustfmt` / `clippy` clean), keep crate dependency direction strictly acyclic, enforce tenant scoping (`company_id`) in every repository query, and never leak decrypted secrets in responses or logs.
- **TypeScript:** Follow strict compiler settings, ES modules, two-space indentation, single quotes, and no semicolons. Use PascalCase for React components/types and camelCase for functions/variables.

## Testing

- Place Rust unit tests in each crate (`#[cfg(test)]`) and HTTP integration tests in `crates/ma-server/tests/`.
- Place frontend/shared Vitest tests (`*.test.ts`) under the relevant `tests/` folder.
- Cover behavior and failure paths, especially tenant isolation, anti-enumeration `404` checks, permissions, and budget controls. The default suites use mocked providers and run offline.

## Commits and Pull Requests

Use Conventional Commit prefixes such as `feat:`, `fix:`, and `test:` (with optional scope, e.g., `feat(server): ...`). Keep commit subjects concise and clear. Pull requests should explain purpose and behavior, list validation commands and results, call out migration or configuration impacts, and never include secrets or local data.

## Configuration and Data Safety

Start from `.env.example` and keep credentials in ignored local environment files. Treat `data/` as local runtime data. Never commit API keys, database files, `/target/`, generated artifacts, or real customer information.
