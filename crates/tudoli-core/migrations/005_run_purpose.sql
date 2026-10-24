-- A run either works on a task or plans a goal (the agent explores the repository and
-- creates the plan in Tudoli).
ALTER TABLE runs ADD COLUMN purpose TEXT NOT NULL DEFAULT 'work' CHECK (purpose IN ('work', 'plan'));
