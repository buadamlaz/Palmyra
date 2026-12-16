-- Local network access is no longer an on/off switch: the allowed IP
-- addresses (`allowed_ips`, empty = every address) decide it instead.
DELETE FROM app_settings WHERE key = 'lan_access_enabled';
