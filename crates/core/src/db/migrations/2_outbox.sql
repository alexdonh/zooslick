-- Messages that the server may not have yet.
CREATE TABLE outbox (
    local_id INTEGER PRIMARY KEY AUTOINCREMENT, -- goes to the server, so never used twice
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    dest TEXT NOT NULL, -- JSON
    content TEXT NOT NULL,
    step TEXT NOT NULL CHECK (step IN ('queued', 'sending', 'failed', 'unclear')),
    idempotency_key TEXT, -- NULL when the server would ignore it
    error TEXT,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX outbox_account ON outbox (account_id);
