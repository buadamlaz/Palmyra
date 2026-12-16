# Schema and migrations

## Migrations

Migrations live in `apps/server/migrations/` and run in order at startup. The first one, `0001_initial_schema.sql` (40 domain tables + 2 FTS5 virtual tables), is frozen. It must not be edited, renamed, reordered, squashed or deleted, and it has no down migration. The migrator records its checksum, so a single changed byte makes every existing database refuse to start with a checksum mismatch.

Every schema change is a new forward-only migration with a four-digit, zero-padded, monotonically increasing name and a `snake_case` description (`0025_*.sql` next).

| Migration | Change |
|---|---|
| `0001_initial_schema.sql` | The initial schema |
| `0002_add_identity_provider_email_linking.sql` | `identity_providers.allow_email_linking` (`oidc` rows `1`, `oauth2` rows `0`, default `0`) |
| `0003_authorization_request_contract.sql` | `oauth_auth_requests` purposes (`login`, `link`, `reauth`) and the `auth_providers_enabled` setting |
| `0004_session_revoked_reason_identity_unlink.sql` | `sessions.revoked_reason` gains `identity_provider_unlinked` |
| `0005_password_login_enabled.sql` | The `password_login_enabled` setting (`security` group, default `true`) |
| `0006_deletion_lifecycle.sql` | `folders.deleting`, `folder_deletions`, `deletion_receipts` and `transfer_sessions.deleted_target_folder_id` with its immutability trigger |
| `0007_idempotency_transfer_envelope.sql` | `idempotency_records.response_json` limit counted in UTF-8 bytes: 6 MiB for `/api/v1/transfers/sessions`, 16 KiB elsewhere |
| `0008_cancellation_cleanup_discovery.sql` | Discovery indexes `ix_s3mp_abandoned` and `ix_tus_uploads_terminated` for cancellation cleanup |
| `0009_tus_staging_cleanup_and_expiry_indexes.sql` | `tus_uploads.staging_removed_at` and the cleanup, retention and session-expiry indexes the TUS reaper uses |
| `0010_relative_path_exact_dot_segments.sql` | `transfer_session_files.relative_path` refuses a `..` segment (not any `..` substring); the table and its upload children are rebuilt |
| `0011_reverse_share_password_failures.sql` | `reverse_share_password_failures`: failed password attempts per reverse share |
| `0012_reverse_share_total_bytes.sql` | `reverse_shares.max_total_bytes` and its default setting |
| `0013_reverse_share_invites.sql` | `reverse_share_invites`: addresses invited to upload through a link |
| `0014_reverse_share_lifecycle.sql` | `reverse_shares.owner_notified_at` and indexes for deleting links and idle anonymous transfers |
| `0015_lockout_per_client_and_link_mail_limits.sql` | `account_lockouts` keyed by user and client address; index for link mail limits |
| `0016_branding_jpeg_logo.sql` | `branding_assets` accepts JPEG |
| `0017_drop_thumbnail_source_limit.sql` | Removes the `thumbnail_source_limit` setting |
| `0018_user_locale_source.sql` | `user_preferences.locale_source` (`user` or `default`) |
| `0019_user_email_self_asserted.sql` | `users.email_self_asserted`: a self-changed address never links an SSO identity by e-mail |
| `0020_received_files_directory.sql` | `received_files.directory`: received files keep their folder tree |
| `0021_backup_schedule.sql` | `backup_schedule`: automatic backup frequency and how many to keep |
| `0022_drop_embed_grants.sql` | Drops `embed_grants` |
| `0023_email_logo_setting.sql` | Removes the `email_logo_mode` setting |
| `0024_allowed_ips.sql` | Removes the `lan_access_enabled` setting; the allowed IP list decides access |

The head schema has 44 domain tables and the 2 FTS5 virtual tables `files_fts` and `received_files_fts`.

A new migration must keep both of these producing the same normalized schema:

```text
empty                     -> head
every released schema    -> head
```

There is no `db push`, no runtime drift repair, no `CREATE TABLE IF NOT EXISTS` reconciliation and no force-reset flag. A migration that fails aborts startup, leaves the database at its last applied migration, and the HTTP listener is never bound.

## Local checks

Run from the repository root:

```sh
cargo nextest run -E 'test(it_schema_golden_matches) or test(it_schema_table_count) or test(it_schema_frozen_migration_matches_baseline)'
```

- `it_schema_golden_matches` migrates a fresh database to head and compares the normalized `sqlite_master` against `apps/server/tests/snapshots/schema.sql`.
- `it_schema_table_count` requires exactly 44 domain tables (`DOMAIN_TABLES` in `apps/server/tests/it_schema_golden.rs`) and the 2 FTS5 virtual tables `files_fts` and `received_files_fts`.
- `it_schema_frozen_migration_matches_baseline` compares the bytes of `0001_initial_schema.sql` with the committed fingerprint `apps/server/tests/fixtures/0001_initial_schema.sha256`.

Regenerating the golden snapshot is an explicit developer action, never automatic:

```sh
PALMYRA_UPDATE_SCHEMA_SNAPSHOT=1 cargo nextest run -E 'test(it_schema_golden_matches)'
```

Regenerate only for an intended schema change or a new migration that changes the normalized schema, and review the resulting diff before committing. The frozen fingerprint is never updated to accept an edit to `0001_initial_schema.sql`; an intended schema change is the next numbered migration.
