-- When a task is due on its day, as HH:MM on the clock of this device. NULL for the whole day.
ALTER TABLE tasks ADD COLUMN due_time TEXT;
-- CalDAV files may have times that were left out until now, so their tasks are read again.
UPDATE tasks SET etag = '' WHERE change IS NULL AND list_id IN
    (SELECT l.id FROM task_lists l JOIN accounts a ON a.id = l.account_id WHERE a.kind = 'caldav');
UPDATE task_lists SET synced_to = NULL, compared_at = NULL
    WHERE account_id IN (SELECT id FROM accounts WHERE kind = 'caldav');
