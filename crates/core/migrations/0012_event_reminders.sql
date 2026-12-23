-- An event can have several reminders: minutes before the start, as `10,60`.
ALTER TABLE events ADD COLUMN reminders TEXT NOT NULL DEFAULT '';
UPDATE events SET reminders = reminder_minutes WHERE reminder_minutes IS NOT NULL;
UPDATE events SET base = json_remove(
        json_set(base, '$.reminders', json(CASE WHEN base ->> 'reminderMinutes' IS NULL THEN '[]'
            ELSE '[' || (base ->> 'reminderMinutes') || ']' END)),
        '$.reminderMinutes')
    WHERE base IS NOT NULL;
-- The app kept one reminder only, so events that can have more are read again.
UPDATE events SET etag = '' WHERE change IS NULL AND remote_id IS NOT NULL
    AND (reminder_minutes IS NOT NULL OR start_date IS NOT NULL);
UPDATE calendars SET sync_token = NULL, compared_at = NULL WHERE remote_id IS NOT NULL;
ALTER TABLE events DROP COLUMN reminder_minutes;
