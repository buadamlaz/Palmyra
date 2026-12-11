-- Failed password attempts on a reverse share, across all clients. The
-- public upload page refuses new attempts once a link has too many recent
-- failures, independent of the per-client rate limit.
CREATE TABLE reverse_share_password_failures (
    id               TEXT NOT NULL PRIMARY KEY,
    reverse_share_id TEXT NOT NULL,
    occurred_at      TEXT NOT NULL,
    ip               TEXT NULL CHECK (ip IS NULL OR length(ip) <= 45),

    FOREIGN KEY (reverse_share_id) REFERENCES reverse_shares(id) ON DELETE CASCADE
);

CREATE INDEX ix_rs_password_failures_share
    ON reverse_share_password_failures(reverse_share_id, occurred_at);
