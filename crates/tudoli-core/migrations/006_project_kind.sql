-- Projects are no longer only code repositories: `kind` is the id of the template they came from.
ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'code';
