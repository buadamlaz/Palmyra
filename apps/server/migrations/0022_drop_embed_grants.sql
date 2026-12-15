-- Palmyra never embeds or previews a file: downloads are always attachments.
-- No route ever created an embed grant, so the table and its indexes go.
DROP INDEX IF EXISTS ix_embed_grants_expiry;
DROP INDEX IF EXISTS ix_embed_grants_owner;
DROP INDEX IF EXISTS ix_embed_grants_file;
DROP INDEX IF EXISTS ux_embed_grants_public_id;
DROP INDEX IF EXISTS ux_embed_grants_token;
DROP TABLE embed_grants;
