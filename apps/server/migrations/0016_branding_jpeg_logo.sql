-- Administrators upload the instance logo as PNG, JPEG or WebP, and the same
-- bytes become the favicon. The branding asset table accepted PNG and WebP
-- only, so it is rebuilt with the wider media-type check. No other table
-- references branding_assets; its rows carry over unchanged.
CREATE TABLE branding_assets_next (
    id                TEXT    NOT NULL PRIMARY KEY,
    kind              TEXT    NOT NULL CHECK (kind IN (
                          'logo','favicon','login_background','email_logo','og_default_image')),
    storage_object_id TEXT    NOT NULL,
    mime_type         TEXT    NOT NULL CHECK (mime_type IN ('image/webp','image/png','image/jpeg')),
    size_bytes        INTEGER NOT NULL CHECK (size_bytes > 0),
    width             INTEGER NULL CHECK (width  IS NULL OR width  BETWEEN 1 AND 8192),
    height            INTEGER NULL CHECK (height IS NULL OR height BETWEEN 1 AND 8192),
    is_current        INTEGER NOT NULL DEFAULT 0 CHECK (is_current IN (0,1)),
    created_at        TEXT    NOT NULL,
    created_by        TEXT    NULL,

    FOREIGN KEY (storage_object_id) REFERENCES storage_objects(id) ON DELETE RESTRICT,
    FOREIGN KEY (created_by)        REFERENCES users(id)           ON DELETE SET NULL
);

INSERT INTO branding_assets_next (
    id, kind, storage_object_id, mime_type, size_bytes, width, height, is_current,
    created_at, created_by
)
SELECT id, kind, storage_object_id, mime_type, size_bytes, width, height, is_current,
       created_at, created_by
  FROM branding_assets;

DROP TABLE branding_assets;
ALTER TABLE branding_assets_next RENAME TO branding_assets;

CREATE UNIQUE INDEX ux_branding_assets_storage_object ON branding_assets(storage_object_id);
CREATE UNIQUE INDEX ux_branding_assets_current        ON branding_assets(kind) WHERE is_current = 1;
CREATE INDEX        ix_branding_assets_kind           ON branding_assets(kind, created_at DESC);
