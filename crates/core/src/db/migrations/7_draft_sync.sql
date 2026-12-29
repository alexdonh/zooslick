-- The draft of the server that this one is; none for those that are only on this device.
ALTER TABLE drafts ADD COLUMN server_id INTEGER;
-- What the server had when both were last the same. Tells which of the two changed since.
ALTER TABLE drafts ADD COLUMN base TEXT;

-- Drafts to delete on the server. Without this, one that was sent while offline would come back.
CREATE TABLE deleted_drafts (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    server_id INTEGER NOT NULL,
    PRIMARY KEY (account_id, server_id)
) STRICT;
