-- Task dependencies: `task_id` cannot start until `blocked_by_id` is done/cancelled.
CREATE TABLE task_deps (
    task_id       INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    blocked_by_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    created_at    TEXT NOT NULL,
    PRIMARY KEY (task_id, blocked_by_id),
    CHECK (task_id != blocked_by_id)
);
CREATE INDEX idx_task_deps_blocker ON task_deps(blocked_by_id);
