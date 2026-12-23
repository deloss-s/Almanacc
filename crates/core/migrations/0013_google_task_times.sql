-- The time of a Google task is now a line in its notes. Times that only this device knows are sent.
UPDATE tasks SET change = 'save', change_version = change_version + 1, attempts = 0, next_at = 0,
        base = json_object('id', id, 'listId', list_id, 'title', title, 'notes', notes, 'dueDate', due_date,
            'dueTime', NULL, 'completed', json('false'))
    WHERE change IS NULL AND remote_id <> '' AND due_time IS NOT NULL AND NOT completed
        AND notes NOT GLOB '*⏰ [0-2][0-9]:[0-5][0-9]*'
        AND list_id IN (SELECT l.id FROM task_lists l JOIN accounts a ON a.id = l.account_id WHERE a.kind = 'google');
-- The server knows nothing of the times in changes that are still waiting either.
UPDATE tasks SET base = json_set(base, '$.dueTime', NULL)
    WHERE change IS NOT NULL AND base IS NOT NULL
        AND list_id IN (SELECT l.id FROM task_lists l JOIN accounts a ON a.id = l.account_id WHERE a.kind = 'google');
-- Another device may have written such lines already, so the rest is read again.
UPDATE tasks SET etag = '' WHERE change IS NULL
    AND list_id IN (SELECT l.id FROM task_lists l JOIN accounts a ON a.id = l.account_id WHERE a.kind = 'google');
UPDATE task_lists SET synced_to = NULL, compared_at = NULL
    WHERE account_id IN (SELECT id FROM accounts WHERE kind = 'google');
