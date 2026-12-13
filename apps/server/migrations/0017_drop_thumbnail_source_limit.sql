-- Palmyra never renders or thumbnails a user's file, so the thumbnail source
-- size limit is no longer a setting. A stored row with a key the settings
-- registry does not know stops startup, so the row an administrator may have
-- saved is removed.
DELETE FROM app_settings WHERE key = 'thumbnail_source_limit';
