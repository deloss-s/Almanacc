-- Addresses behind the words of a link were left out of Google's descriptions, so these events are read again.
UPDATE events SET etag = '' WHERE change IS NULL AND description <> '' AND calendar_id IN
    (SELECT c.id FROM calendars c JOIN accounts a ON a.id = c.account_id WHERE a.kind = 'google');
UPDATE calendars SET sync_token = NULL, compared_at = NULL
    WHERE account_id IN (SELECT id FROM accounts WHERE kind = 'google');
