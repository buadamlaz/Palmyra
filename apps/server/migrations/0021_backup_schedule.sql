-- The automatic backup schedule set on the Settings page: how often a backup
-- of the database and the instance key is written to the data directory's
-- backups folder, and how many automatic backups are kept. One row, created
-- here with automatic backups off.
CREATE TABLE backup_schedule (
    id          INTEGER NOT NULL PRIMARY KEY CHECK (id = 1),
    frequency   TEXT    NOT NULL DEFAULT 'off'
                        CHECK (frequency IN ('off', 'daily', 'weekly', 'monthly')),
    keep_count  INTEGER NOT NULL DEFAULT 7 CHECK (keep_count BETWEEN 1 AND 100),
    updated_at  TEXT    NULL
);

INSERT INTO backup_schedule (id) VALUES (1);
