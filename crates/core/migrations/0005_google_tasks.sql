-- How the user calls the account. Empty for no name of its own. `name` is what recipients see.
ALTER TABLE accounts ADD COLUMN label TEXT NOT NULL DEFAULT '';
-- Hides all calendars of the account and keeps which of them were visible.
ALTER TABLE accounts ADD COLUMN calendars_visible INTEGER NOT NULL DEFAULT 1;
-- Like `mail` and `calendar`.
ALTER TABLE accounts ADD COLUMN tasks INTEGER;
UPDATE accounts SET tasks = 1 WHERE kind = 'demo';

-- NULL for lists that exist only on this device.
ALTER TABLE task_lists ADD COLUMN remote_id TEXT;
-- The time of the newest change that is stored here, as the server writes it.
ALTER TABLE task_lists ADD COLUMN synced_to TEXT;
-- When all tasks were compared, not only the changed ones.
ALTER TABLE task_lists ADD COLUMN compared_at INTEGER;
CREATE UNIQUE INDEX task_lists_by_remote_id ON task_lists (account_id, remote_id);

-- NULL for a task that the server never heard of, '' if it may have been created there.
ALTER TABLE tasks ADD COLUMN remote_id TEXT;
-- The other columns are the same as in `events`.
ALTER TABLE tasks ADD COLUMN etag TEXT NOT NULL DEFAULT '';
ALTER TABLE tasks ADD COLUMN change TEXT;
ALTER TABLE tasks ADD COLUMN base TEXT;
ALTER TABLE tasks ADD COLUMN change_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN next_at INTEGER NOT NULL DEFAULT 0;
CREATE INDEX tasks_by_list ON tasks (list_id, remote_id);
CREATE INDEX tasks_by_change ON tasks (next_at) WHERE change IS NOT NULL;
