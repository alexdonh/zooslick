CREATE TABLE realms (
    uuid TEXT PRIMARY KEY,
    server TEXT NOT NULL
) STRICT;

CREATE TABLE devices (
    realm TEXT NOT NULL REFERENCES realms (uuid) ON DELETE CASCADE,
    token_id TEXT NOT NULL,
    token_kind TEXT NOT NULL,
    token TEXT NOT NULL,
    ios_app_id TEXT,
    PRIMARY KEY (realm, token_id)
) STRICT;

-- The last row of each statistics table that a server has sent. The rows are thrown
-- away, but the server sends them again unless it hears that they arrived.
CREATE TABLE received (
    server TEXT NOT NULL,
    statistic TEXT NOT NULL,
    last_id INTEGER NOT NULL,
    PRIMARY KEY (server, statistic)
) STRICT;
