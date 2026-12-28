CREATE TABLE accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT, -- names the stored key, so never used twice
    realm_url TEXT NOT NULL,
    realm_name TEXT NOT NULL,
    realm_icon TEXT NOT NULL,
    user_id INTEGER NOT NULL,
    email TEXT NOT NULL,
    feature_level INTEGER NOT NULL,
    server_version TEXT NOT NULL,
    last_used INTEGER NOT NULL,
    UNIQUE (realm_url, user_id)
) STRICT;
