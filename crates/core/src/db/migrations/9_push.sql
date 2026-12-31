-- The id that the server gave this app, for notifications. Not in `accounts`, because an
-- updated share extension copies that table before the app has upgraded it.
CREATE TABLE push_device (
    account_id INTEGER PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    device_id INTEGER NOT NULL
) STRICT;

-- The keys themselves are in the `SecretStore`. Old ones stay for a while, as notifications
-- can arrive late.
CREATE TABLE push_key (
    id INTEGER PRIMARY KEY, -- random; notifications name it
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL,
    superseded_at INTEGER
) STRICT;
