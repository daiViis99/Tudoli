# Tudoli for AI agents

Tudoli is the user's task list. Agents use it through the `tudoli` CLI or the MCP server. Both
operate on the same local database as the desktop app, so the user sees your changes immediately,
attributed to you.

## Identity, output and exit codes

| Setting | How |
| --- | --- |
| Who you are | `--agent <name>` or `TUDOLI_AGENT=<name>` (e.g. `claude`, `codex`, `cursor`). Without it, changes are attributed to the user. Over MCP the client name is used (override with `tudoli mcp --agent <name>`). |
| JSON output | `--json` or `TUDOLI_OUTPUT=json`. Errors become `{"error": {"code", "message"}}`. |
| Project | Detected from the current git repository (linked via `tudoli init`), or `-P KEY` / `TUDOLI_PROJECT`. `-A` means all projects. |
| Database | `TUDOLI_DB=/path/file.db` (defaults to the platform data dir). |

Exit codes: `0` ok · `1` internal · `2` not found · `3` permission denied · `4` invalid input ·
`5` conflict (e.g. task claimed by another agent).

## Recommended workflow

1. `tudoli context` — what's in progress, overdue, next up, and queued for agents.
2. `tudoli next --claim` — take the best task assigned to you or to any agent
   (it becomes *In Progress* and is marked as yours). Or `tudoli claim KEY-12`.
3. `tudoli show KEY-12` — read the description, subtasks and earlier comments.
4. Work. Report with `tudoli comment KEY-12 "…"` (markdown is fine). Add follow-ups with
   `tudoli add "…" --parent KEY-12`.
5. Finish with `tudoli done KEY-12`, or hand back with `tudoli edit KEY-12 --status Review`, or
   `tudoli release KEY-12` if you stop.

Never delete tasks unless asked — set `--status Cancelled` instead. Deleting is disabled for agents
by default.

## Dependencies and plans

Tasks can wait for other tasks (`blocked_by`). Blocked tasks are skipped by `tudoli queue` /
`next --claim` / `agent_queue`, and `claim` on a blocked task fails with exit code 5. Finishing or
cancelling a blocker unblocks its dependents (logged as `task.unblocked`). To break a goal down,
call `create_plan` once instead of creating tasks one by one:

```json
{ "goal": "Ship dark mode", "assignee": "agent:*",
  "steps": [ { "title": "Design tokens" },
             { "title": "Implement toggle", "depends_on": [0] },
             { "title": "Tests", "depends_on": [1] } ] }
```

## CLI reference

```text
tudoli init [--name N] [--key K] [--path DIR]     link a git repo to a project
tudoli project list|add|show|edit|archive|unarchive|rm
tudoli list [--blocked | --ready] [-s STATUS] [-c CATEGORY] [-p PRIORITY] [--min-priority P] [-t TAG]...
            [--assignee me|agent:NAME|agent:*|none] [--claimed-by agent:NAME|any|none]
            [--due-before D] [--due-after D] [--today] [--overdue] [-q TEXT]
            [--parent REF] [-a include closed] [-A all projects] [--flat]
            [--sort manual|priority|due|created|updated|title] [-n LIMIT]
tudoli show REF
tudoli add TEXT... [-d DESC] [-p PRIO] [--due D] [-t TAG]... [--status S] [--parent REF]
                   [--assign WHO] [--repeat RULE] [--remind D]... [--start D] [--end D]
                   [--estimate MIN] [--link URL]... [--field NAME=VALUE]... [--raw]
tudoli edit REF [--title T] [-d DESC] [--append TEXT] [-s STATUS] [-p PRIO] [--due D|none]
                [-t +tag|-tag]... [--assign WHO|none] [--parent REF|none] [--to-project KEY]
                [--repeat RULE|none] [--estimate MIN] [--link URL]... [--field NAME=VALUE|none]
tudoli done REF...            complete (recurring tasks spawn the next occurrence)
tudoli reopen REF
tudoli rm REF...
tudoli comment REF TEXT...
tudoli schedule REF [--due D] [--start D] [--end D | --duration MIN] [--remind D]
                    [--repeat RULE] [--clear]
tudoli agenda [--days 7] [--from D] [-A]
tudoli queue [-u include unassigned] [-t TAG] [-A] [-n N]
tudoli next [--claim] [-u] [-t TAG] [-A]
tudoli dep add TASK BLOCKER | tudoli dep rm TASK BLOCKER   TASK waits for BLOCKER (cycles rejected)
tudoli plan "Goal" -s "Design" -s "Build <- 1" -s "Test <- 2" [--assign agent]
tudoli plan --file plan.json|-                           same, from JSON (see create_plan below)
tudoli habit ls|add NAME [--days mon,wed | --times 3]|check NAME|uncheck NAME|rm NAME   habits and streaks
tudoli day [today|tomorrow|DATE] [--apply [--defer-rest]]   propose (and apply) a schedule for a day
tudoli project add NAME --template personal|home|health|finance|travel|learning|shopping   non-code projects
tudoli plan --into KEY-12 --file -                       plan INTO an existing goal (steps become its subtasks)
tudoli plan "Goal" --with claude                         let an agent explore the repo and make the plan (foreground)
tudoli claim REF | tudoli release REF [--keep-status]
tudoli context [-A]
tudoli log [--since D] [--actor user|agents|agent:NAME] [--task REF] [-n N]
tudoli tags | tudoli statuses | tudoli field list|add|rm
tudoli agent list|allow|deny|scope|reset|default|rm     (user only)
tudoli api METHOD '{"json":"params"}'                   raw access to every core method
tudoli mcp                                              MCP server on stdio
tudoli instructions                                     snippet for CLAUDE.md / AGENTS.md
tudoli export                                           whole database as JSON
```

### Values

- **References:** `KEY-12` (project key + number) or a numeric id.
- **Dates:** ISO 8601 / RFC 3339, `today`, `tomorrow 9:00`, `fri`, `next monday 14:30`, `+3d`,
  `+2d 09:30`, `in 2 weeks`, `next week`, `eow`, `eom`, `24.12.`, `oct 12 5pm`. Date-only values
  are all-day.
- **Priority:** `none`, `low`, `medium`, `high`, `urgent` (or `1`–`4`, 1 = urgent).
- **Recurrence:** `daily`, `weekdays`, `weekly`, `every monday`, `mon,thu`, `every 2 weeks`, `3d`,
  `monthly`, or any RRULE such as `FREQ=MONTHLY;BYMONTHDAY=1`.
- **Assignee:** `me`, `agent:<name>` (a bare name also means an agent), `agent:*` = any agent's
  queue, `none`.

### Quick-add syntax

`tudoli add` (and the app's input bar) understand inline tokens:

| Token | Meaning | Example |
| --- | --- | --- |
| `#tag` | tag | `#backend` |
| `!prio` | priority | `!high`, `!1` |
| `@date` | due date (`_` = space, a following time is included) | `@tomorrow 9:00`, `@next_monday` |
| `^KEY` | project | `^WEB` |
| `~rule` | recurrence | `~weekdays`, `~every_2_weeks` |
| `>who` | assignee | `>me`, `>agent`, `>claude` |

## MCP

```sh
claude mcp add tudoli -- tudoli mcp            # Claude Code
```

```json
{ "mcpServers": { "tudoli": { "command": "tudoli", "args": ["mcp"] } } }
```

Tools (all map onto the same core methods as the CLI):

| Tool | Purpose |
| --- | --- |
| `get_context` | Project snapshot: counts, in progress, overdue, next up, agent queue, recent activity |
| `list_projects` | Projects with keys and repo paths |
| `list_tasks` | Filtered task query |
| `get_task` | Full task with subtasks, comments, reminders, history |
| `create_task` / `quick_add` | Create tasks (structured or quick-add syntax) |
| `update_task` | Change fields (`null` clears), `add_tags`/`remove_tags`, move projects |
| `complete_task` / `reopen_task` | Lifecycle (recurring tasks return `next`) |
| `delete_task` | Permanent delete (usually not permitted) |
| `add_comment` | Progress notes |
| `schedule_task` | Due date, time block (`start` + `end`/`duration_min`), reminder, recurrence |
| `get_agenda` | Upcoming days grouped |
| `get_repo_context` / `read_repo_file` | Read-only view of the project's repository folder (structure, key docs, recent commits; secrets excluded) |
| `plan_with_agent` | User-only: start a planning run — the agent explores the repo and calls `create_plan` with `parent` |
| `list_habits` / `create_habit` / `check_habit` / `uncheck_habit` | Habits with streaks, `due_today`, last 14 days |
| `plan_day` / `apply_day_plan` | Proposed time blocks for a day (read-only) / put accepted blocks on the calendar |
| `create_plan` | Goal (or `parent` = existing task) + steps with `depends_on` (zero-based indexes), created atomically; `assignee: "agent:*"` queues the steps |
| `add_dependency` / `remove_dependency` | Make a task wait for another (blocked tasks never appear in the agent queue) |
| `agent_queue` / `claim_next_task` / `claim_task` / `release_task` | Agent work queue |
| `list_proposals` | Your proposals/review requests and the user's decisions (with rejection notes) |
| `list_statuses` / `list_tags` / `list_fields` | Workflow metadata |
| `list_activity` | Audit log |
| `create_project` | New project (optionally linked to a repo path) |

Inside a linked repository the MCP server defaults `project` to that repo's project; pass
`"project": "*"` for all projects.

## Autonomy and the Review inbox

Each agent has an autonomy level (set by the user; **new agents start in `review`**):

| Level | What happens |
| --- | --- |
| `suggest` | Every change you make is stored as a *proposal* and the call **succeeds** with `{"pending_review": true, "proposal_id": N}`. Nothing is applied until the user approves it. Comments and claiming still work. |
| `review` | Changes apply, but `done` / `complete_task` (and setting the status to Done) only moves the task to **Review** and opens a review request (`review_requested: true`). The user approves → Done, or rejects → back to In Progress with a note. |
| `autonomous` | Everything applies immediately. |

Don't retry a pending call. Check on decisions with `tudoli review list --actor agent:NAME -a` /
the `list_proposals` MCP tool: a rejection carries a `note` (also posted as a task comment) —
read it and fix the work. Agents can never approve or reject proposals.

```sh
tudoli review list|approve|reject ID... [-m NOTE]     # user
tudoli agent autonomy claude review                   # user
```

## Being dispatched

The user can start you on a task from the app (**Run**) or with `tudoli dispatch KEY-12 --with <you>`.
Then: the task is already claimed for you; you run inside the project's repository, by default in an
isolated git worktree on branch `tudoli/KEY-12`; `TUDOLI_AGENT`, `TUDOLI_DB`, `TUDOLI_PROJECT` and
`TUDOLI_RUN_ID` are set and `tudoli` is on your `PATH`. Your prompt is the task (description,
subtasks, dependencies, earlier comments). Commit on the branch, `tudoli comment` your progress,
and finish with `tudoli done` (which may only request a review, see above). If the process exits
non-zero or is cancelled, Tudoli posts a note on the task and releases your claim.
Agents cannot dispatch other agents. User-side: `tudoli runs [ls|show|log|cancel|test]`.

## Proofroom (game asset review)

When a task's game assets are reviewed in Proofroom, put the task key on the Proofroom task:
`create_task` with `external_ref: "WEB-12"`, `link_external`, or `proof create --ref WEB-12`.
The user's Tudoli syncs the review results back:

| In Proofroom | In Tudoli |
| --- | --- |
| version waiting for review | task moves to **Review** |
| version returned | task goes back to the agent queue (Todo, unclaimed, same assignee) with the reviewer's comments as a comment |
| approved / in the game | task is **Done** (a pending Tudoli review request is closed) |
| `finish_work` report | a task in the Inbox |

Don't complete such a task yourself before it is approved; pick it up again when it reappears in
your queue (`tudoli next --claim`). Configuring and running the sync is user-only
(`tudoli proofroom url|login|sync|status`, or Settings → Integrations → Proofroom).

## Permissions

Capabilities: `read`, `create`, `update`, `delete`, `schedule`, `claim`, `comment`, optionally
limited to project keys. The default policy allows everything except `delete`. Agents can never
change settings or permissions. The user manages them in the app or with:

```sh
tudoli agent list
tudoli agent allow claude delete
tudoli agent deny codex schedule,claim
tudoli agent scope cursor WEB,API
tudoli agent default --deny create
```
