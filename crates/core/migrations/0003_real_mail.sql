-- Connection settings as JSON. Passwords are never here: they live in the system's secret storage.
ALTER TABLE accounts ADD COLUMN settings TEXT NOT NULL DEFAULT '{}';
ALTER TABLE accounts ADD COLUMN notify INTEGER NOT NULL DEFAULT 1;
-- Why the account does not sync now, or NULL.
ALTER TABLE accounts ADD COLUMN problem TEXT;

-- Where the server keeps the message. NULL for local messages and while a move is not confirmed.
ALTER TABLE messages ADD COLUMN remote_folder TEXT;
-- Where the sender wants answers, if not at the own address.
ALTER TABLE messages ADD COLUMN reply_to TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN remote_uid INTEGER;
-- The Message-ID header without angle brackets.
ALTER TABLE messages ADD COLUMN message_id TEXT NOT NULL DEFAULT '';
ALTER TABLE messages ADD COLUMN body_text TEXT NOT NULL DEFAULT '';

CREATE UNIQUE INDEX messages_by_uid ON messages (account_id, remote_folder, remote_uid)
    WHERE remote_uid IS NOT NULL;
CREATE INDEX messages_by_message_id ON messages (account_id, message_id) WHERE message_id <> '';

-- Every Message-ID that a message has or mentions. Messages that share one belong together.
CREATE TABLE message_refs (
    message    INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    account_id INTEGER NOT NULL,
    reference  TEXT NOT NULL,
    PRIMARY KEY (message, reference)
) STRICT, WITHOUT ROWID;
CREATE INDEX message_refs_by_reference ON message_refs (account_id, reference);

-- Folders on the server and how far each one is synced.
CREATE TABLE remote_folders (
    account_id   INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    path         TEXT NOT NULL,
    mailbox      TEXT NOT NULL,
    uid_validity INTEGER,
    uid_next     INTEGER,
    modseq       INTEGER,
    message_count INTEGER,
    unseen       INTEGER,
    -- All older messages are here too.
    complete     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, path)
) STRICT;

-- Local changes that the server does not have yet, at most one of a kind per message.
CREATE TABLE outbox (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    message    INTEGER REFERENCES messages (id) ON DELETE CASCADE,
    kind       TEXT NOT NULL,
    -- JSON: the state to return to when the server refuses, or what to delete.
    payload    TEXT NOT NULL,
    version    INTEGER NOT NULL DEFAULT 0,
    attempts   INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    next_at    INTEGER NOT NULL,
    -- Being worked on right now.
    taken      INTEGER NOT NULL DEFAULT 0,
    -- The message may have left already, so it must not be sent again without a check.
    uncertain  INTEGER NOT NULL DEFAULT 0,
    UNIQUE (message, kind)
) STRICT;
CREATE INDEX outbox_by_time ON outbox (account_id, next_at);

-- What the user must be told, even if it happened while the app was closed.
CREATE TABLE notices (
    id         INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    text       TEXT NOT NULL
) STRICT;

CREATE TABLE image_senders (address TEXT PRIMARY KEY) STRICT;

-- Search covers the whole text and the recipients. Read and starred marks do not touch the index.
DROP TRIGGER messages_fts_insert;
DROP TRIGGER messages_fts_delete;
DROP TRIGGER messages_fts_update;
DROP TABLE messages_fts;

CREATE VIRTUAL TABLE messages_fts USING fts5 (
    sender_name, sender_address, recipients, subject, body_text,
    content = 'messages', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
UPDATE messages SET body_text = snippet;
INSERT INTO messages_fts (messages_fts) VALUES ('rebuild');

CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts (rowid, sender_name, sender_address, recipients, subject, body_text)
    VALUES (new.id, new.sender_name, new.sender_address, new.recipients, new.subject, new.body_text);
END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, sender_name, sender_address, recipients, subject, body_text)
    VALUES ('delete', old.id, old.sender_name, old.sender_address, old.recipients, old.subject, old.body_text);
END;

CREATE TRIGGER messages_fts_update
AFTER UPDATE OF sender_name, sender_address, recipients, subject, body_text ON messages BEGIN
    INSERT INTO messages_fts (messages_fts, rowid, sender_name, sender_address, recipients, subject, body_text)
    VALUES ('delete', old.id, old.sender_name, old.sender_address, old.recipients, old.subject, old.body_text);
    INSERT INTO messages_fts (rowid, sender_name, sender_address, recipients, subject, body_text)
    VALUES (new.id, new.sender_name, new.sender_address, new.recipients, new.subject, new.body_text);
END;
