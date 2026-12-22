-- Like `mail` and `calendar`. Google has to be asked first, so its accounts start without contacts.
ALTER TABLE accounts ADD COLUMN contacts INTEGER;
UPDATE accounts SET contacts = 1 WHERE kind IN ('demo', 'caldav');

-- An address book of a CardDAV server or a label of Google.
CREATE TABLE contact_lists (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    -- Holds the contacts that are in no other list. Accounts without such a list keep each contact
    -- in exactly one.
    is_main INTEGER NOT NULL DEFAULT 0,
    read_only INTEGER NOT NULL DEFAULT 0,
    visible INTEGER NOT NULL DEFAULT 1,
    -- These columns are the same as in `calendars`.
    remote_id TEXT,
    synced_to TEXT,
    compared_at INTEGER
);
CREATE UNIQUE INDEX contact_lists_by_remote_id ON contact_lists (account_id, remote_id);

CREATE TABLE contacts (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    -- A `Card` as JSON.
    card TEXT NOT NULL,
    -- The imported vCard, until the server has the contact. It can have more than `card`.
    source TEXT,
    -- These columns are the same as in `tasks`.
    remote_id TEXT,
    etag TEXT NOT NULL DEFAULT '',
    change TEXT,
    base TEXT,
    change_version INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_at INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX contacts_by_remote_id ON contacts (account_id, remote_id);
CREATE INDEX contacts_by_change ON contacts (next_at) WHERE change IS NOT NULL;

CREATE TABLE contact_members (
    contact_id INTEGER NOT NULL REFERENCES contacts (id) ON DELETE CASCADE,
    list_id INTEGER NOT NULL REFERENCES contact_lists (id) ON DELETE CASCADE,
    PRIMARY KEY (contact_id, list_id)
) WITHOUT ROWID;
CREATE INDEX contact_members_by_list ON contact_members (list_id);
