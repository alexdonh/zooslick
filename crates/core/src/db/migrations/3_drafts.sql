-- Text that was not sent yet. Stays when the person has to sign in again.
CREATE TABLE drafts (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    place TEXT NOT NULL, -- the same for every spelling of a topic
    dest TEXT NOT NULL, -- JSON
    content TEXT NOT NULL,
    attachments TEXT NOT NULL, -- JSON
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (account_id, place)
) STRICT;
