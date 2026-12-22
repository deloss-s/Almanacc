-- `mailbox` is one of inbox, drafts, sent, archive, spam, trash, or `folder:<name>`.
ALTER TABLE messages ADD COLUMN mailbox TEXT NOT NULL DEFAULT 'inbox';
ALTER TABLE messages ADD COLUMN thread_id TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN starred INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN recipients TEXT NOT NULL DEFAULT '';
-- JSON array of {"name", "size"}.
ALTER TABLE messages ADD COLUMN attachments TEXT NOT NULL DEFAULT '[]';
-- Only drafts use these. `quoted_id` is the message that a reply quotes.
ALTER TABLE messages ADD COLUMN cc TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN bcc TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN quoted_id INTEGER;

UPDATE messages SET thread_id = remote_id;

CREATE INDEX messages_by_mailbox ON messages (mailbox, received_at DESC, id DESC);
CREATE INDEX messages_by_thread ON messages (account_id, thread_id, received_at);

CREATE TABLE folders (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    PRIMARY KEY (account_id, name)
) STRICT;

CREATE TABLE calendars (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    color      TEXT NOT NULL,
    visible    INTEGER NOT NULL DEFAULT 1,
    read_only  INTEGER NOT NULL DEFAULT 0
) STRICT;

-- Timed events use starts_at and ends_at. All-day events use dates, never midnight timestamps;
-- end_date is the last day, inclusive.
CREATE TABLE events (
    id               INTEGER PRIMARY KEY,
    calendar_id      INTEGER NOT NULL REFERENCES calendars (id) ON DELETE CASCADE,
    title            TEXT NOT NULL,
    starts_at        INTEGER,
    ends_at          INTEGER,
    start_date       TEXT,
    end_date         TEXT,
    location         TEXT NOT NULL,
    description      TEXT NOT NULL,
    guests           TEXT NOT NULL,
    reminder_minutes INTEGER,
    CHECK ((starts_at IS NOT NULL AND ends_at >= starts_at AND start_date IS NULL AND end_date IS NULL)
        OR (starts_at IS NULL AND ends_at IS NULL AND end_date >= start_date))
) STRICT;

CREATE INDEX events_by_time ON events (starts_at);
CREATE INDEX events_by_date ON events (start_date);

CREATE TABLE task_lists (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    name       TEXT NOT NULL
) STRICT;

CREATE TABLE tasks (
    id        INTEGER PRIMARY KEY,
    list_id   INTEGER NOT NULL REFERENCES task_lists (id) ON DELETE CASCADE,
    title     TEXT NOT NULL,
    notes     TEXT NOT NULL,
    due_date  TEXT,
    completed INTEGER NOT NULL
) STRICT;
