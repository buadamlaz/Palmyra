-- Addresses an owner invited to upload through a receive link, with the
-- last invitation mail sent to each. An address appears once per link.
CREATE TABLE reverse_share_invites (
    id               TEXT    NOT NULL PRIMARY KEY,
    reverse_share_id TEXT    NOT NULL,
    email            TEXT    NOT NULL CHECK (length(email) BETWEEN 3 AND 254),
    email_normalized TEXT    NOT NULL,
    invited_at       TEXT    NOT NULL,
    last_sent_at     TEXT    NULL,
    send_count       INTEGER NOT NULL DEFAULT 0 CHECK (send_count >= 0),
    last_send_state  TEXT    NULL CHECK (last_send_state IS NULL OR
                                         last_send_state IN ('pending','sent','failed','skipped_no_smtp')),
    -- The outbox row of the last queued mail; its state tells whether that
    -- mail went out. Not a foreign key: outbox rows may be pruned.
    last_outbox_id   TEXT    NULL,

    FOREIGN KEY (reverse_share_id) REFERENCES reverse_shares(id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX ux_reverse_share_invites_email
    ON reverse_share_invites(reverse_share_id, email_normalized);
CREATE INDEX ix_reverse_share_invites_share
    ON reverse_share_invites(reverse_share_id, invited_at);

-- Share recipients remember their last queued mail the same way.
ALTER TABLE share_recipients ADD COLUMN last_outbox_id TEXT NULL;
