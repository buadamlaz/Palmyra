-- Failed sign-ins lock an account only for the client address they came
-- from, so a stranger cannot lock somebody else out by guessing badly. The
-- lockout table is keyed by (user, client address); '' stands for a request
-- whose address is unknown. Existing rows carry over under ''.
CREATE TABLE account_lockouts_by_client (
    user_id         TEXT    NOT NULL,
    client_ip       TEXT    NOT NULL DEFAULT '' CHECK (length(client_ip) <= 45),
    failed_count    INTEGER NOT NULL DEFAULT 0 CHECK (failed_count >= 0),
    first_failed_at TEXT    NULL,
    last_failed_at  TEXT    NULL,
    locked_until    TEXT    NULL,
    lock_count      INTEGER NOT NULL DEFAULT 0 CHECK (lock_count >= 0),
    cleared_at      TEXT    NULL,
    cleared_by      TEXT    NULL,
    updated_at      TEXT    NOT NULL,

    PRIMARY KEY (user_id, client_ip),
    FOREIGN KEY (user_id)    REFERENCES users(id) ON DELETE CASCADE,
    FOREIGN KEY (cleared_by) REFERENCES users(id) ON DELETE SET NULL
);

INSERT INTO account_lockouts_by_client (
    user_id, client_ip, failed_count, first_failed_at, last_failed_at, locked_until,
    lock_count, cleared_at, cleared_by, updated_at
)
SELECT user_id, '', failed_count, first_failed_at, last_failed_at, locked_until,
       lock_count, cleared_at, cleared_by, updated_at
  FROM account_lockouts;

DROP TABLE account_lockouts;
ALTER TABLE account_lockouts_by_client RENAME TO account_lockouts;

CREATE INDEX ix_account_lockouts_locked ON account_lockouts(locked_until) WHERE locked_until IS NOT NULL;

-- Link mails (share recipients, receive-link invites) are counted across
-- the whole instance per hour; this index keeps that count to the window.
CREATE INDEX ix_email_outbox_link_mail ON email_outbox(created_at)
    WHERE batch_key GLOB 'link-mail:*';

-- Whether users may mail their links at all, and how many such mails the
-- instance queues per hour from all users together.
INSERT INTO app_settings
    (key, group_name, value_type, value_json, is_secret, key_version, updated_at)
VALUES
    ('link_mail_enabled', 'public_links', 'boolean', 'true', 0, 1, '2026-12-12T00:00:00.000Z'),
    ('link_mail_instance_hourly_limit', 'public_links', 'integer', '500', 0, 1,
     '2026-12-12T00:00:00.000Z');
