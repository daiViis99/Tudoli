# Tudoli — contributor notes

- Rust workspace: `crates/tudoli-core` (all domain logic + SQLite), `crates/tudoli-cli` (CLI, MCP,
  dev bridge), `crates/tudoli-voice` (voice assistant) and `crates/tudoli-proofroom` (Proofroom review sync) — the only crates with network/keychain deps, `apps/desktop/src-tauri` (Tauri shell). Frontend in `apps/desktop/src` (React 19,
  TypeScript, Tailwind v4, TanStack Query, zustand).
- Every operation goes through `tudoli_core::api::dispatch` — add new features there (and to
  `METHODS`) so the app, CLI and MCP stay in sync. Mutations take an `Actor`, call `authorize`,
  and `emit` an event inside one transaction (`in_tx` uses savepoints, so it nests safely).
- Schema changes: add `crates/tudoli-core/migrations/00N_*.sql` and append it to `MIGRATIONS` in
  `db.rs`. Keep TS types in `apps/desktop/src/api/types.ts` in sync with `models.rs`.
- Tool definitions for agents *and* the voice assistant live in `tudoli-core/src/tools.rs`; every new
  API method must be classified in `api.rs` (`READ_ONLY_METHODS` / `DESTRUCTIVE_METHODS`, enforced by a test).
- Agents never get UI/OS powers: dispatch, review decisions, settings and permissions are user-only.
- UI commands/shortcuts live in `apps/desktop/src/keys/actions.ts`; theme tokens in
  `src/theme/themes.ts` (CSS variables consumed by Tailwind via `@theme inline` in `index.css`).
- Checks: `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings`, `cargo test`,
  and in `apps/desktop`: `pnpm typecheck && pnpm lint && pnpm test`.
