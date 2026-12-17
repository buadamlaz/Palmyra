-- Two options of a share for its owner: a mail when files are downloaded
-- through the link (throttled like the receive-link mail, hence
-- `owner_notified_at`), and deleting the shared files once the link expires
-- (`expiry_cleaned_at` marks a share whose files were dealt with).
ALTER TABLE shares ADD COLUMN notify_downloads INTEGER NOT NULL DEFAULT 0
    CHECK (notify_downloads IN (0,1));
ALTER TABLE shares ADD COLUMN owner_notified_at TEXT NULL;
ALTER TABLE shares ADD COLUMN delete_on_expiry INTEGER NOT NULL DEFAULT 0
    CHECK (delete_on_expiry IN (0,1));
ALTER TABLE shares ADD COLUMN expiry_cleaned_at TEXT NULL;

-- Shares whose files are deleted when they expire, for the upkeep pass.
CREATE INDEX ix_shares_delete_on_expiry ON shares(expires_at)
    WHERE delete_on_expiry = 1 AND expiry_cleaned_at IS NULL;
