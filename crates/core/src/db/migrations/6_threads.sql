-- Goes before the text: where a reply cannot be in the thread of its message.
ALTER TABLE outbox ADD COLUMN quote TEXT;
-- A copy goes to the channel once the server has the message.
ALTER TABLE outbox ADD COLUMN also_in_channel INTEGER NOT NULL DEFAULT 0;
