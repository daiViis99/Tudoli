-- Tudoli schema v1

CREATE TABLE projects (
    id           INTEGER PRIMARY KEY,
    name         TEXT NOT NULL,
    key          TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description  TEXT,
    repo_path    TEXT UNIQUE,
    color        TEXT,
    icon         TEXT,
    archived     INTEGER NOT NULL DEFAULT 0,
    next_number  INTEGER NOT NULL DEFAULT 1,
    position     REAL NOT NULL DEFAULT 0,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);

CREATE TABLE statuses (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    category    TEXT NOT NULL CHECK (category IN ('todo', 'in_progress', 'done', 'cancelled')),
    color       TEXT,
    position    REAL NOT NULL DEFAULT 0
);

CREATE TABLE tasks (
    id               INTEGER PRIMARY KEY,
    project_id       INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    number           INTEGER NOT NULL,
    title            TEXT NOT NULL,
    description      TEXT NOT NULL DEFAULT '',
    status_id        INTEGER NOT NULL REFERENCES statuses(id),
    priority         INTEGER NOT NULL DEFAULT 0,
    parent_id        INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
    due_at           TEXT,
    due_all_day      INTEGER NOT NULL DEFAULT 0,
    scheduled_start  TEXT,
    scheduled_end    TEXT,
    estimate_min     INTEGER,
    assignee         TEXT,
    claimed_by       TEXT,
    claimed_at       TEXT,
    recurrence       TEXT,
    links            TEXT NOT NULL DEFAULT '[]',
    position         REAL NOT NULL DEFAULT 0,
    created_by       TEXT NOT NULL,
    updated_by       TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL,
    completed_at     TEXT,
    UNIQUE (project_id, number)
);
CREATE INDEX idx_tasks_status ON tasks(status_id);
CREATE INDEX idx_tasks_due ON tasks(due_at);
CREATE INDEX idx_tasks_parent ON tasks(parent_id);
CREATE INDEX idx_tasks_assignee ON tasks(assignee);

CREATE TABLE tags (
    id     INTEGER PRIMARY KEY,
    name   TEXT NOT NULL UNIQUE COLLATE NOCASE,
    color  TEXT
);

CREATE TABLE task_tags (
    task_id  INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    tag_id   INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (task_id, tag_id)
);

CREATE TABLE field_defs (
    id          INTEGER PRIMARY KEY,
    project_id  INTEGER REFERENCES projects(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('text', 'number', 'select', 'date', 'bool', 'url')),
    options     TEXT NOT NULL DEFAULT '[]',
    position    REAL NOT NULL DEFAULT 0
);

CREATE TABLE field_values (
    task_id   INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    field_id  INTEGER NOT NULL REFERENCES field_defs(id) ON DELETE CASCADE,
    value     TEXT NOT NULL,
    PRIMARY KEY (task_id, field_id)
);

CREATE TABLE reminders (
    id         INTEGER PRIMARY KEY,
    task_id    INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    remind_at  TEXT NOT NULL,
    fired_at   TEXT
);
CREATE INDEX idx_reminders_pending ON reminders(remind_at) WHERE fired_at IS NULL;

CREATE TABLE comments (
    id          INTEGER PRIMARY KEY,
    task_id     INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    author      TEXT NOT NULL,
    body        TEXT NOT NULL,
    created_at  TEXT NOT NULL
);

CREATE TABLE views (
    id        INTEGER PRIMARY KEY,
    name      TEXT NOT NULL,
    icon      TEXT,
    layout    TEXT NOT NULL DEFAULT 'list' CHECK (layout IN ('list', 'kanban', 'calendar')),
    filter    TEXT NOT NULL DEFAULT '{}',
    group_by  TEXT,
    position  REAL NOT NULL DEFAULT 0
);

CREATE TABLE agents (
    name         TEXT PRIMARY KEY,
    permissions  TEXT,
    first_seen   TEXT NOT NULL,
    last_seen    TEXT NOT NULL
);

CREATE TABLE events (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts         TEXT NOT NULL,
    actor      TEXT NOT NULL,
    action     TEXT NOT NULL,
    entity     TEXT NOT NULL,
    entity_id  INTEGER,
    summary    TEXT NOT NULL,
    data       TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX idx_events_entity ON events(entity, entity_id);

CREATE TABLE settings (
    key    TEXT PRIMARY KEY,
    value  TEXT NOT NULL
);
