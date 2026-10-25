-- Habits and routines: tracked per day, independent of tasks.
CREATE TABLE habits (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    icon        TEXT,
    color       TEXT,
    project_id  INTEGER REFERENCES projects(id) ON DELETE SET NULL,
    -- daily: every day; days: the listed weekdays; weekly: `target` times a week, any day
    cadence     TEXT NOT NULL DEFAULT 'daily' CHECK (cadence IN ('daily', 'days', 'weekly')),
    days        TEXT NOT NULL DEFAULT '[]',
    target      INTEGER NOT NULL DEFAULT 1 CHECK (target BETWEEN 1 AND 7),
    start_date  TEXT NOT NULL,
    archived    INTEGER NOT NULL DEFAULT 0,
    position    REAL NOT NULL DEFAULT 0,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE habit_checks (
    habit_id    INTEGER NOT NULL REFERENCES habits(id) ON DELETE CASCADE,
    day         TEXT NOT NULL,
    note        TEXT,
    created_at  TEXT NOT NULL,
    PRIMARY KEY (habit_id, day)
);
