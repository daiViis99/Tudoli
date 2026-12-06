<p align="center"><img src="apps/desktop/public/tudoli.svg" width="72" alt="Tudoli logo"></p>

<h1 align="center">Tudoli</h1>

<p align="center">A minimalist, keyboard-first to-do app for developers — and for the AI agents working alongside them.</p>

Tudoli is a desktop app (Tauri + React) backed by a local SQLite database. The same database is
exposed to AI agents through a **CLI** (`tudoli`) and an **MCP server** (`tudoli mcp`), so Claude
Code, Codex, Cursor and friends can read your tasks, create and update them, plan work and pick
tasks up from an agent queue. Every change is attributed — you always see what an agent did, and
you decide what each agent is allowed to do.

## Features

- **Projects = git repositories.** `tudoli init` links a repo; inside it the CLI and MCP server
  target that project automatically. Tasks get stable references like `WEB-12`.
- **Quick add** with inline syntax: `Fix login #auth !high @tomorrow_9:00 ^WEB ~weekly >agent`.
- **List, board and calendar** layouts, subtasks, tags, custom statuses, custom fields
  (text, number, select, date, bool, URL), markdown descriptions, links and comments.
- **Planning:** due dates, calendar time blocks (drag to schedule / move / resize), desktop
  reminders, recurring tasks (`daily`, `weekdays`, `every mon,thu`, any RRULE), Today / Upcoming
  views and an agenda.
- **Agent queue:** hand work to agents (`A` key or `>agent`), agents `claim` tasks, comment their
  progress and complete them; you watch it live.
- **Dependencies & goal plans:** tasks can block each other; agents only receive unblocked work,
  and `tudoli plan` / MCP `create_plan` turns a goal into a dependent subtask graph atomically.
- **Not just for code:** project templates (Personal, Home, Health, Money, Travel, Learning,
  Shopping) bring fitting statuses, fields and starter tasks; agents can plan those projects too.
- **Habits:** daily / weekday / N-times-a-week routines with streaks (`tudoli habit`, the Habits
  view, voice: "I did my run").
- **Plan my day:** `tudoli day` / the Today view / voice proposes time blocks for overdue, due and
  in-progress tasks around what is already scheduled; you accept, then it lands on the calendar.
- **Agent-made plans with repo context:** a project's repository folder is readable by Tudoli
  (`get_repo_context`, `read_repo_file`; secret files like `.env` are never exposed). "Plan with an
  agent" (`tudoli plan "Goal" --with claude`, the app, or voice) does not plan by itself: it
  launches the chosen agent, which explores the repo, creates the steps with dependencies in
  Tudoli (`tudoli plan --into KEY-N`) and leaves a note — the voice assistant then only summarizes.
- **Review inbox & autonomy:** per agent *suggest* (changes wait for approval), *review* (finished
  work waits for approval) or *autonomous*; approve/reject with a note the agent can read.
- **Agent dispatch:** press *Run* on a task (or `tudoli dispatch KEY-12 --with claude`) and Tudoli
  starts the agent in an isolated git worktree, streams its log, and cleans up if it fails or is
  cancelled. Commands are editable per agent (Settings → Agents → Dispatch).
- **Voice control (optional):** hold a key, say “add a task fix the login bug for tomorrow, high
  priority” or “open the calendar” or “run claude on WEB-5”. Bring your own OpenAI API key (kept in
  the system keychain, never in the UI or database); switch it off any time. Deleting, cancelling
  runs, starting agents and approving agents’ work ask for an on-screen confirmation first.
- **Proofroom sync (optional):** game assets reviewed in [Proofroom](https://github.com/daiViis99/proofroom)
  update the linked tasks. Agents put the task key (e.g. `GAME-12`) on their Proofroom task; a
  version waiting for review moves the task to *Review*, a returned one goes back to the agent queue
  with the reviewer's comments, an approved one is *Done*, and an agent's "finished" report lands in
  the Inbox. Settings → Integrations → Proofroom (address + agent token, kept in the system
  keychain), or `tudoli proofroom url <address>`, `tudoli proofroom login`, `tudoli proofroom sync`.
- **Permissions & audit log:** per-agent capabilities (read, create, update, delete, schedule,
  claim, comment) and project scopes; every change lands in the activity log with its actor.
- **Fully customizable:** 8 built-in themes plus a theme editor with JSON import/export, accent
  color, font, size, density, radius; every shortcut is remappable (including `g i`-style
  sequences); command palette (`⌘K` / `Ctrl+K`); saved views.
- **Local-first:** one SQLite file, no account, no server. Live updates when agents change things.

## Repository layout

```
crates/tudoli-core   Domain logic, SQLite storage, permissions, dates, recurrence, JSON API
crates/tudoli-cli    `tudoli` binary: CLI, MCP server (stdio), dev HTTP bridge
crates/tudoli-voice  Voice control: speech-to-text + tool-calling assistant, keychain-stored API key
crates/tudoli-proofroom  Proofroom review sync (network + keychain-stored agent token)
apps/desktop         Tauri v2 app: src-tauri (Rust shell) + src (React/TypeScript UI)
docs/AGENTS.md       Guide for AI agents: CLI reference, MCP tools, conventions
```

All three front ends (desktop app, CLI, MCP) call the same dispatcher in
`crates/tudoli-core/src/api.rs`, so behaviour and permission checks are identical everywhere.

## Getting started

Requirements: Rust (stable), Node 20+, pnpm, and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS
(on Debian/Ubuntu: `libwebkit2gtk-4.1-dev libsoup-3.0-dev librsvg2-dev`).

```sh
# CLI
cargo install --path crates/tudoli-cli
tudoli --help

# Desktop app (dev)
cd apps/desktop
pnpm install
pnpm tauri dev

# Desktop app (release bundle, includes the CLI as a sidecar)
pnpm tauri build
```

The app's **Settings → CLI & MCP** can put the bundled `tudoli` binary on your `PATH`.

### UI development in a browser

```sh
cd apps/desktop
pnpm bridge      # tudoli serve --features voice: HTTP bridge on 127.0.0.1:7878 (localhost origins only)
pnpm dev:web     # Vite on http://localhost:1420 talking to the bridge
```

## Using it with agents

```sh
cd ~/code/my-repo
tudoli init                                   # link the repo → project MYRE
tudoli add "Write migration for users table #db !high >agent"

# Claude Code
claude mcp add tudoli -- tudoli mcp

# ...or any agent that can run shell commands
export TUDOLI_AGENT=codex TUDOLI_OUTPUT=json
tudoli next --claim
tudoli comment MYRE-1 "Migration written, running tests"
tudoli done MYRE-1
```

Run `tudoli instructions` to print a snippet for your `CLAUDE.md` / `AGENTS.md`. See
[docs/AGENTS.md](docs/AGENTS.md) for the full CLI reference and MCP tool list.

Agents can’t delete tasks or change settings and permissions by default; adjust per agent with
`tudoli agent allow|deny|scope` or in **Settings → Agents & permissions**.

## Windows install

You don't need Rust or Visual Studio to get Tudoli on Windows — GitHub builds the installer:

1. Open the repository's **Actions** tab → **Windows build** → pick the latest successful run
   (or start one with *Run workflow*), then download the **tudoli-windows** artifact.
   Tagged releases (`v*`) publish the same files under **Releases**.
2. Run the setup `.exe` (or the `.msi`). The installer is unsigned, so Windows SmartScreen may
   warn: *More info → Run anyway*.
3. Start Tudoli, open **Settings → CLI & MCP** and click **Install CLI**; it is copied to
   `%LOCALAPPDATA%\Programs\Tudoli` — add that folder to your `PATH`. (The standalone
   `tudoli-cli-windows-x64.exe` from the artifact works too; rename it to `tudoli.exe`.)
4. Connect agents: `claude mcp add tudoli -- tudoli mcp`, and run `tudoli init` inside a repo.

## Data

The database lives at `~/.local/share/tudoli/tudoli.db` (Linux),
`~/Library/Application Support/tudoli/tudoli.db` (macOS) or `%APPDATA%\tudoli\tudoli.db`
(Windows). Override it with `TUDOLI_DB=/path/to/file.db`. `tudoli export` dumps everything as JSON.

## Development

```sh
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace              # core unit + integration tests, CLI and MCP tests
cd apps/desktop && pnpm typecheck && pnpm lint && pnpm test
```

`cargo test` at the root only builds the core and CLI (the default workspace members), so it runs
without the Tauri system libraries.
