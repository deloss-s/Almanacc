-- Every date of a series is an event. `series` is the server's name of what they have in common, and `planned` the time
-- at which the date was planned originally, such as 20260301 or 20260301T110000Z.
ALTER TABLE events ADD COLUMN series TEXT;
ALTER TABLE events ADD COLUMN planned TEXT;
-- The change of a series that has made this row, or that will remove it. The server does not know of it yet.
ALTER TABLE events ADD COLUMN made_by INTEGER;
ALTER TABLE events ADD COLUMN hidden_by INTEGER;
CREATE INDEX events_by_series ON events (calendar_id, series);

CREATE TABLE series (
    calendar_id INTEGER NOT NULL REFERENCES calendars (id) ON DELETE CASCADE,
    id          TEXT NOT NULL,
    -- The value of an RRULE. Empty if the series has only single dates.
    repeat      TEXT NOT NULL,
    PRIMARY KEY (calendar_id, id)
) STRICT;

CREATE TABLE series_changes (
    id               INTEGER PRIMARY KEY,
    calendar_id      INTEGER NOT NULL REFERENCES calendars (id) ON DELETE CASCADE,
    base_calendar_id INTEGER NOT NULL REFERENCES calendars (id) ON DELETE CASCADE,
    -- Empty for a new series.
    series           TEXT NOT NULL,
    planned          TEXT NOT NULL,
    -- Names what is created, and marks what was changed, so that a repeated attempt does nothing twice.
    new_id           TEXT NOT NULL,
    following        INTEGER NOT NULL,
    new_rule         INTEGER NOT NULL,
    -- The event that the user has opened, before and after, as JSON. No `event` means a deletion.
    before           TEXT,
    event            TEXT,
    attempts         INTEGER NOT NULL DEFAULT 0,
    next_at          INTEGER NOT NULL
) STRICT;

-- The events are read again, now with their series.
UPDATE events SET etag = '' WHERE change IS NULL;
UPDATE calendars SET sync_token = NULL, compared_at = NULL;
