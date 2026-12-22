CREATE TABLE settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE accounts (
    id          INTEGER PRIMARY KEY,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    address     TEXT NOT NULL,
    color       TEXT NOT NULL,
    mail_cursor TEXT,
    UNIQUE (kind, address)
) STRICT;

CREATE TABLE messages (
    id             INTEGER PRIMARY KEY,
    account_id     INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    remote_id      TEXT NOT NULL,
    sender_name    TEXT NOT NULL,
    sender_address TEXT NOT NULL,
    subject        TEXT NOT NULL,
    snippet        TEXT NOT NULL,
    body_html      TEXT NOT NULL,
    received_at    INTEGER NOT NULL,
    unread         INTEGER NOT NULL,
    UNIQUE (account_id, remote_id)
) STRICT;

CREATE INDEX messages_by_date ON messages (received_at DESC, id DESC);

CREATE VIRTUAL TABLE messages_fts USING fts5 (
    sender_name, sender_address, subject, snippet,
    content = 'messages', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts (rowid, sender_name, sender_address, subject, snippet)
    VALUES (new.id, new.sender_name, new.sender_address, new.subject, new.snippet);
END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, sender_name, sender_address, subject, snippet)
    VALUES ('delete', old.id, old.sender_name, old.sender_address, old.subject, old.snippet);
END;

CREATE TRIGGER messages_fts_update AFTER UPDATE ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, sender_name, sender_address, subject, snippet)
    VALUES ('delete', old.id, old.sender_name, old.sender_address, old.subject, old.snippet);
    INSERT INTO messages_fts (rowid, sender_name, sender_address, subject, snippet)
    VALUES (new.id, new.sender_name, new.sender_address, new.subject, new.snippet);
END;

CREATE TABLE sync_runs (
    id           INTEGER PRIMARY KEY,
    trigger      TEXT NOT NULL,
    ui_started   INTEGER NOT NULL,
    started_at   INTEGER NOT NULL,
    finished_at  INTEGER,
    new_messages INTEGER NOT NULL DEFAULT 0,
    error        TEXT
) STRICT;
