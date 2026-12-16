# Operator configuration

Palmyra reads its infrastructure configuration from `PALMYRA_*` environment variables once, at startup (ARCHITECTURE §7.2, §8.1 step 1). Product policy — SMTP, branding, quotas, session and password policy, retention — is Admin configuration stored in the database and is never read from the environment.

Palmyra boots with no environment variables at all. An empty value (`PALMYRA_BASE_URL=`) is treated as unset. Enumerated and boolean values are case-insensitive.

## Variables

| Variable | Default | Accepted values |
|---|---|---|
| `PALMYRA_HOST` | `0.0.0.0` | an IPv4 or IPv6 address |
| `PALMYRA_PORT` | `5487` | `1`–`65535` |
| `PALMYRA_BASE_URL` | `http://localhost:<PALMYRA_PORT>` | absolute `http`/`https` URL with a host; a path is allowed; no query, fragment or credentials |
| `PALMYRA_DATA_DIR` | `/data` | a directory path |
| `PALMYRA_FILES_DIR` | `files` inside `PALMYRA_DATA_DIR` (`/files` in the Docker image) | a directory path; when set it must already exist. See [Files directory](#files-directory) |
| `PALMYRA_TRUST_PROXY` | `auto` | `auto`, `off`, or a comma-separated list of IP addresses/CIDR ranges |
| `PALMYRA_LAN_ACCESS` | unset (the setting decides) | `on` or `off` (also `true`/`false`). When set it decides local network access over the setting in Settings > General; see [Recovery](recovery.md#network-settings-lock-you-out) |
| `PALMYRA_LOG_LEVEL` | `info` | a log filter directive |
| `PALMYRA_LOG_FORMAT` | `json` | `json`, `pretty` |
| `PALMYRA_STORAGE_PROVIDER` | `local` | `local`, `s3` |
| `PALMYRA_STORAGE_ORPHAN_REAP` | `false` | `true`, `false` |
| `PALMYRA_DB_READ_CONNECTIONS` | `4` | `1`–`16` |
| `PALMYRA_DB_SYNCHRONOUS` | `full` | `full`, `normal` |
| `PALMYRA_ZIP_MAX_ENTRIES` | `100000` | `1`–`10000000` |
| `PALMYRA_JOB_WORKERS` | `2` | `1`–`64` |
| `PALMYRA_SHUTDOWN_GRACE_SECS` | `30` | `1`–`3600` |
| `PALMYRA_UPLOAD_BUFFER_BYTES` | `262144` | `4096`–`16777216` |
| `PALMYRA_MAX_CONCURRENT_TRANSFERS` | `3` | `1`–`64`; advisory, surfaced to the web app |
| `PALMYRA_DEFAULT_LANGUAGE` | — | suggested locale for first setup only; never overrides a saved instance default |

### Files directory

With local storage, uploaded files live in the files directory: finished files in `objects/` and uploads still arriving in `uploads/`. The database, settings, instance key and backups stay in the data directory. Set `PALMYRA_FILES_DIR` to keep the files on another disk, for example a large disk while the database stays on an SSD. Keep the whole files directory on one volume: a finished upload then moves into place by rename instead of being copied.

Palmyra writes a marker, `.palmyra-files`, at the root of the files directory and checks it at every start. The marker is derived from `instance.key`, so it names the installation that owns the files. Startup stops with `STARTUP_FILES_VOLUME_MISMATCH` when the marker belongs to another installation, or when it is missing while the database lists stored files (usually a volume that is not mounted). An empty files directory is marked only while the database lists no files.

With `PALMYRA_STORAGE_PROVIDER=s3` the files live in the bucket and no files directory is used.

### S3 storage (`PALMYRA_STORAGE_PROVIDER=s3`)

| Variable | Default | Accepted values |
|---|---|---|
| `PALMYRA_S3_ENDPOINT` | **required** | `http`/`https` URL, host and port only |
| `PALMYRA_S3_REGION` | **required** | region name |
| `PALMYRA_S3_BUCKET` | **required** | an existing bucket |
| `PALMYRA_S3_ACCESS_KEY` | **required** | secret; never logged or displayed |
| `PALMYRA_S3_SECRET_KEY` | **required** | secret; never logged or displayed |
| `PALMYRA_S3_PUBLIC_ENDPOINT` | `PALMYRA_S3_ENDPOINT` | browser-facing `http`/`https` URL, host and port only |
| `PALMYRA_S3_PROFILE` | `generic` | `generic`, `aws`, `minio`, `r2`, `rustfs`, `b2`, `gcs`, `wasabi`, `garage` |
| `PALMYRA_S3_FORCE_PATH_STYLE` | `true` | `true`, `false` |
| `PALMYRA_S3_CA_FILE` | — | path to a PEM bundle trusted by the S3 client only |
| `PALMYRA_S3_REJECT_UNAUTHORIZED` | `true` | `true`, `false` |
| `PALMYRA_S3_MULTIPART_TTL_HOURS` | `24` | `1`–`720` |
| `PALMYRA_S3_REQUIRE_PART_CHECKSUMS` | profile default | `true`, `false` |

The provider profile is never inferred from the endpoint hostname: set `PALMYRA_S3_PROFILE` explicitly.

`PALMYRA_S3_MULTIPART_TTL_HOURS` is how long an unfinished multipart upload may go without any part activity before Palmyra abandons it, aborts it at the provider and releases its reserved quota. Every part request (signing, reporting, listing, proxying) restarts the clock; process restarts never do. Palmyra checks hourly. Separately, every six hours and once per start Palmyra lists the bucket's incomplete uploads and aborts the ones it has no record of that are older than 24 hours (for example after a crash during creation). Not every provider can enumerate incomplete uploads: when Palmyra cannot (the log says so with `listing_unsupported` or `listing_incomplete`), uploads it knows about are still expired and aborted, and only unknown leftovers wait for the provider. Adding the bucket lifecycle rule `AbortIncompleteMultipartUpload` with `DaysAfterInitiation: 7` is recommended as an additional safeguard; it never replaces Palmyra's own cleanup.

A provider that requires a checksum on every uploaded part cannot take browser-direct uploads, because a browser cannot compute the checksum. Palmyra then uploads parts itself (browser → Palmyra → S3): slower, bounded to eight 8 MiB parts in flight, and limited to files of 83 047 219 200 bytes (77.34375 GiB). Palmyra logs one `WARN` at startup (`data_plane=proxied`, `checksum_requirement=operator|profile`) and `/health/ready` reports `"dataPlane": "proxied"` and `"proxyCeilingBytes"`.

Set `PALMYRA_S3_REQUIRE_PART_CHECKSUMS=true` to turn this mode on for a provider that has no matching profile (for example `generic`), or `false` to force direct uploads even on `r2`. Unset, the profile decides (`r2` requires checksums; every other profile does not). Precedence: the explicit variable, then the profile default, then the storage self-test: the self-test tries a browser-shaped part at startup and switches an `r2`-defaulted deployment back to direct uploads if the provider accepts it (`"dataPlane": "direct"`, no warning), but it never overrides an explicit value and never turns the mode on. Existing uploads keep the part plan they were created with: an upload with 8 MiB parts can continue in either mode, an upload with larger parts cannot be proxied and must be restarted.

Uploads are never cut off for taking long. A part that stops sending data for 60 seconds is refused and the browser retries it.

## Startup failures and warnings

Any invalid value stops startup with `STARTUP_CONFIG_INVALID`. The message lists every offending variable with the value received and the rule it broke. Secret values, and URL values that contain credentials, are reported as `(value withheld)`.

These conditions start normally but are reported as warnings:

| Condition | Warning |
|---|---|
| `PALMYRA_BASE_URL` unset | `STARTUP_BASE_URL_DEFAULTED`: generated links, e-mail links and OAuth callbacks point at `http://localhost:<PALMYRA_PORT>`, and browsers reaching Palmyra through any other origin have state-changing requests refused. Set `PALMYRA_BASE_URL` for every reverse-proxy, LAN or public deployment. |
| `PALMYRA_S3_REJECT_UNAUTHORIZED=false` | TLS verification is disabled for the S3 client only. Prefer `PALMYRA_S3_CA_FILE`. |
| `PALMYRA_S3_*` set while the provider is `local` | the S3 variables are ignored |
| `uploads/` and `objects/` in the files directory are on different filesystems | `STARTUP_UPLOADS_STORAGE_CROSS_DEVICE`: each finished upload is copied instead of renamed, so it is written twice. Mount one volume at `PALMYRA_FILES_DIR`. |
| an unrecognized `PALMYRA_*` variable | the variable is ignored; check it for typos |

### Visitor addresses behind a proxy

Sign-in protection and rate limits work per visitor address. With the default
`PALMYRA_TRUST_PROXY=auto` Palmyra finds it without any setup:

- A direct connection (an A record and port forwarding, or the local network)
  is the visitor itself.
- A connection from Cloudflare's published edge ranges (an orange-cloud A
  record) carries the visitor in `CF-Connecting-IP`.
- A connection from a private address that asks for the public host is a
  tunnel connector (`cloudflared`) or a reverse proxy on your network; the
  visitor is `CF-Connecting-IP`, else the last `X-Forwarded-For` entry.

Requests on a local address (`192.168.x.x`, `localhost`, extra local names)
always keep their own peer address. Someone inside your network who connects
to the server directly and names the public host can still choose the address
they appear from. To rule that out, set `PALMYRA_TRUST_PROXY` to the exact
address of your proxy (for example the fixed address of the `cloudflared`
container); `off` never reads forwarded headers.

Proxy and tunnel setups (Host header, 421, nginx/Caddy/Cloudflare Tunnel examples): see [reverse-proxy.md](reverse-proxy.md).

`PALMYRA_TRUST_PROXY` has no trust-all mode: `all`, `*`, `0.0.0.0/0` and `::/0` are rejected. `PALMYRA_UID` and `PALMYRA_GID` do not exist; run the container with Docker's `user:` instead.

## Background jobs

`PALMYRA_JOB_WORKERS` sets how many background jobs run at the same time. The number of queued jobs never changes it. Jobs are rows in the `jobs` table of `palmyra.db`, so queued work survives restarts and is included in backups.

- A job that fails is retried later: 30 seconds after the first failure, doubling after each further failure up to 6 hours, with ±20 % random spread. A job that runs out of attempts is marked `dead`, logged at `ERROR` as `job.dead_lettered`, and is never retried automatically.
- On `SIGTERM`/`SIGINT` Palmyra stops starting new jobs first. Jobs already running get up to `PALMYRA_SHUTDOWN_GRACE_SECS` to finish. A job still running when the grace period ends stays claimed, and the next start runs it again once its 5-minute lease expires. The same happens after a crash or `SIGKILL`.
- Abandoned uploads clean themselves up. An upload that receives no byte for 24 hours expires, and a transfer session expires 7 days after it was created however active it was. The `tus.expire_stale` job runs every 15 minutes (and once right after a start that followed a long downtime), releases the storage quota the upload had reserved, and removes its staging files. Files that were already completed are never touched. Finished upload records are deleted 7 days after their staging files were removed, and finished transfer sessions 30 days after they ended. A staging file that cannot be removed (for example a permission error) is logged as `upload staging could not be removed` and retried every 15 minutes.
- To inspect jobs that failed permanently: `SELECT id, kind, attempts, last_error, updated_at FROM jobs WHERE state = 'dead';`. `last_error` holds an error code and the job id only, never the handler's own error text.
