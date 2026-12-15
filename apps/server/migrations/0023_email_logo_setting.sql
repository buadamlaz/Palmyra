-- The e-mail logo is now one switch in the general settings that embeds the
-- site logo. The old per-mail logo mode had no screen and goes.
DELETE FROM app_settings WHERE key = 'email_logo_mode';
