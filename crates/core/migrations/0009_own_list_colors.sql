-- The user's own color for a task list. NULL for the color of the account.
ALTER TABLE task_lists ADD COLUMN own_color TEXT;
