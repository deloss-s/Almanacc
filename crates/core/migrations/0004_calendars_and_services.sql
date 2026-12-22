-- What the account offers: NULL means nothing, 0 that the user has switched it off.
ALTER TABLE accounts ADD COLUMN mail INTEGER DEFAULT 1;
ALTER TABLE accounts ADD COLUMN calendar INTEGER;
UPDATE accounts SET calendar = 1 WHERE kind = 'demo';

-- NULL for calendars that exist only on this device.
ALTER TABLE calendars ADD COLUMN remote_id TEXT;
ALTER TABLE calendars ADD COLUMN sync_token TEXT;
-- When all events were compared, not only the changed ones.
ALTER TABLE calendars ADD COLUMN compared_at INTEGER;
CREATE UNIQUE INDEX calendars_by_remote_id ON calendars (account_id, remote_id);

ALTER TABLE events ADD COLUMN remote_id TEXT;
ALTER TABLE events ADD COLUMN etag TEXT NOT NULL DEFAULT '';
-- A local change that the server does not have yet: 'save' or 'delete'.
ALTER TABLE events ADD COLUMN change TEXT;
-- The event as the server knows it, as JSON. NULL when the server does not know it.
ALTER TABLE events ADD COLUMN base TEXT;
ALTER TABLE events ADD COLUMN change_version INTEGER NOT NULL DEFAULT 0;
ALTER TABLE events ADD COLUMN attempts INTEGER NOT NULL DEFAULT 0;
ALTER TABLE events ADD COLUMN next_at INTEGER NOT NULL DEFAULT 0;
CREATE INDEX events_by_remote_id ON events (remote_id);
CREATE INDEX events_by_calendar ON events (calendar_id);
CREATE INDEX events_by_change ON events (next_at) WHERE change IS NOT NULL;
