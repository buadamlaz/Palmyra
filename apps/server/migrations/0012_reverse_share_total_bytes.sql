-- A per-link ceiling on the bytes a reverse share may receive in total.
-- NULL means no ceiling. Received files and uploads still in flight both
-- count against it.
ALTER TABLE reverse_shares
    ADD COLUMN max_total_bytes INTEGER NULL
        CHECK (max_total_bytes IS NULL OR max_total_bytes > 0);

-- The value a new upload link starts with. Owners may change or clear it
-- per link; an administrator may change it or set it to NULL (unlimited).
INSERT INTO app_settings
    (key, group_name, value_type, value_json, is_secret, key_version, updated_at)
VALUES
    ('reverse_share_default_max_total_bytes', 'public_links', 'integer', '1073741824', 0, 1,
     '2026-12-11T00:00:00.000Z');
