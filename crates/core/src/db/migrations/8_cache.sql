-- What the server had, for when it cannot be reached. Never more than a copy, so rows that
-- cannot be read may be skipped.
CREATE TABLE snapshot (
    account_id INTEGER PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    json TEXT NOT NULL,
    saved_at INTEGER NOT NULL,
    generation INTEGER NOT NULL -- counts event queues: what an older one brought may be outdated
) STRICT;

CREATE TABLE messages (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    id INTEGER NOT NULL,
    channel_id INTEGER, -- NULL for direct messages, and so is the topic
    topic_key TEXT, -- the same for every spelling
    dm_key TEXT,
    sender_id INTEGER NOT NULL,
    ts INTEGER NOT NULL,
    json TEXT NOT NULL,
    generation INTEGER NOT NULL, -- the queue that kept it current last
    PRIMARY KEY (account_id, id)
) STRICT, WITHOUT ROWID;
CREATE INDEX messages_topic ON messages (account_id, channel_id, topic_key, id);
CREATE INDEX messages_channel ON messages (account_id, channel_id, id);
CREATE INDEX messages_dm ON messages (account_id, dm_key, id);

-- The conversations of which `messages` has everything between two ids. Without this, gaps
-- between them would not show.
CREATE TABLE cached_range (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    place TEXT NOT NULL,
    channel_id INTEGER,
    oldest INTEGER NOT NULL,
    newest INTEGER NOT NULL,
    generation INTEGER NOT NULL,
    PRIMARY KEY (account_id, place)
) STRICT, WITHOUT ROWID;

-- The first message of each topic, as far as it was looked up.
CREATE TABLE thread_root (
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    channel_id INTEGER NOT NULL,
    topic_key TEXT NOT NULL,
    root_id INTEGER NOT NULL,
    PRIMARY KEY (account_id, channel_id, topic_key)
) STRICT, WITHOUT ROWID;
