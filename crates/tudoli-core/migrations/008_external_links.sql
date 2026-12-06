-- Links between Tudoli tasks and items in external tools (Proofroom review tasks, ...).
CREATE TABLE external_links (
    system       TEXT NOT NULL,
    external_id  TEXT NOT NULL,
    task_id      INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    url          TEXT,
    -- Last state seen in the external tool (e.g. "in_review:v2:pending"); changes are applied once.
    state        TEXT NOT NULL DEFAULT '',
    title        TEXT,
    synced_at    TEXT NOT NULL,
    PRIMARY KEY (system, external_id)
);
CREATE INDEX idx_external_links_task ON external_links(task_id);
