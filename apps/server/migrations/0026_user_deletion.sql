ALTER TABLE users ADD COLUMN deletion_requested_at TEXT NULL;

CREATE INDEX ix_users_deletion ON users(id) WHERE deletion_requested_at IS NOT NULL;
CREATE INDEX ix_users_live ON users(id, deletion_requested_at);
