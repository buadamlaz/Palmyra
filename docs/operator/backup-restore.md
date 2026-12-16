# Backup and restore

## A complete backup is three artifacts

Back up all three together. None of them is useful alone.

1. **The database backup** written by `palmyra db backup`.
2. **`instance.key`** from the data directory (`/data/instance.key`). It seals every recoverable secret stored in the database: TOTP secrets, the SMTP password and identity-provider client secrets. Keep it with every database backup. A database restored without its `instance.key` keeps all users and files, but SMTP and external login stop working until their secrets are re-entered, and every user must re-enroll TOTP.
3. **The files**: the files directory (`PALMYRA_FILES_DIR`; `/files` in the Docker image, `files/` inside the data directory when unset) for local storage, or the S3 bucket for S3 storage. The database describes files; it does not contain their bytes. Back up the directory whole, including the `.palmyra-files` marker at its root.

The database backup alone is **not** a complete backup.

`uploads/` in the files directory holds unfinished uploads and does not need to be backed up.

## Backups from the Settings page

Administrators can take backups in the web app under **Settings → Backup**, without a shell:

- **Back up now** writes one ZIP holding a consistent copy of the database (`palmyra.db`, taken with `VACUUM INTO` while the server keeps serving) and `instance.key`.
- **Automatic backups** take the same ZIP every day, week or month (30 days). The schedule is checked hourly. Only the newest automatic backups are kept, up to the count you set (1–100). Backups taken by hand are never deleted by the schedule.
- Backups are written to `backups/` in the data directory (`/data/backups/`), owner-only, as `palmyra-backup-<UTC time>-auto.zip` or `-manual.zip`. A backup appears under its final name only when it is complete.
- Downloading or deleting a backup needs a recent sign-in. Creating, downloading and deleting backups and changing the schedule are audited (`BACKUP_CREATED`, `BACKUP_DOWNLOADED`, `BACKUP_DELETED`, `BACKUP_SCHEDULE_CHANGED`).

These backups do **not** include the file storage, and they live on the same disk as the data they protect. Copy them elsewhere, together with a backup of the files directory or the S3 bucket. A backup holds `instance.key`, so keep it as safe as a password.

To restore one, unzip it and follow [Restore](#restore): `palmyra.db` is the database backup file and `instance.key` goes next to it.

## Backing up the database

```sh
palmyra db backup --out /data/backup
```

The command writes a single, consistent, compacted SQLite file with SQLite's `VACUUM INTO` and prints its path:

```text
/data/backup/palmyra-20260922T031500Z.db
```

- The file name is `palmyra-<UTC timestamp>.db`, so backups sort by time.
- The output directory must already exist.
- An existing file is never overwritten; the command fails instead.
- The file is written under a temporary name and renamed only once it is complete and flushed to disk, so a failed or interrupted backup never leaves a file that looks like a finished backup.
- The file has no `-wal` or `-shm` companion files and can be copied anywhere.

By default the command takes ownership of the data directory and refuses to run while a Palmyra server is using it. To back up a running instance, add `--allow-concurrent`:

```sh
palmyra db backup --out /data/backup --allow-concurrent
```

With `--allow-concurrent` the database is only read. The backup is a snapshot of the database at one instant, and the server keeps serving and writing while it is taken.

In a container, run the command inside the running container so it uses the same `PALMYRA_DATA_DIR`:

```sh
docker exec palmyra palmyra db backup --out /data/backup --allow-concurrent
```

Then copy the backup file, `instance.key` and the files directory (or take an S3 bucket snapshot) to your backup destination.

### Never copy a live `palmyra.db`

Do not back up a running instance by copying `palmyra.db`. Palmyra uses SQLite's write-ahead log: recent changes live in `palmyra.db-wal` until they are checkpointed, so copying `palmyra.db` alone produces a torn, inconsistent snapshot. Copying `palmyra.db` together with its `-wal` file is also unsafe while the server writes to them. Use `palmyra db backup`.

## Checking the database

```sh
palmyra db check
```

Runs SQLite's integrity check and prints its result. An intact database prints `ok` and the command exits `0`. Otherwise every reported problem is printed and the command exits with a non-zero status. The check opens the database read-only; it never migrates or modifies it.

Like `db backup`, it refuses to run while a Palmyra server is using the data directory unless `--allow-concurrent` is given.

## Applying migrations

```sh
palmyra migrate
```

Applies the database migrations built into this Palmyra binary and exits. Running it again on a current database changes nothing. The server applies the same migrations when it starts, so this command is only needed to migrate at a chosen moment. It always refuses to run while a Palmyra server is using the data directory.

## Restore

Restore in this order:

1. Stop Palmyra.
2. Restore the files directory (or the S3 bucket).
3. Restore `instance.key` to the data directory with mode `0600`, owned by the user Palmyra runs as.
4. Restore the database: copy the backup file to `palmyra.db` in the data directory and delete any `palmyra.db-wal` and `palmyra.db-shm` files left there.
5. Start Palmyra.

Restore the three artifacts from the same backup. A database newer than the files has rows pointing at missing files; files newer than the database have no row that refers to them. A database that lists files does not start next to a files directory without its marker (`STARTUP_FILES_VOLUME_MISMATCH`); see [Files directory](configuration.md#files-directory).

Before starting Palmyra, you can verify the restored database with `palmyra db check`.

## Exit status

| Status | Meaning |
|---|---|
| `0` | success |
| `1` | the command failed while running (for example, SQLite reported an error during the backup) |
| `65` | the integrity check found problems |
| `66` | there is no database in the data directory |
| `73` | the backup destination is not usable, or the backup file already exists |
| `78` | the data directory is in use by a running Palmyra server, or the configuration, data directory or database cannot be used |

Every failure prints one line to standard error that starts with `FATAL:` and a stable error code, such as `STARTUP_DATA_DIR_IN_USE` or `CLI_BACKUP_EXISTS`. The commands never print secrets.
