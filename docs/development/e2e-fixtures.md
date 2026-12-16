# E2E instance fixtures

The release-container E2E suite (`tests/e2e`) exercises Palmyra only through its browser and HTTP surface. Two scenarios need instance settings in place before the container starts: outbound SMTP (password reset through a real SMTP sink) and the mandatory local two-factor policy (forced password change followed by 2FA enrollment). These are not operator configuration, so no environment variable exists for them and none is added for tests. `palmyra-e2e-fixture` prepares exactly those two preconditions and nothing else.

## Contract

`palmyra-e2e-fixture` is a second binary of `palmyra-server`.

- It exists only under the `e2e-fixture` Cargo feature, which is off by default. The binary is declared with `required-features`, so `cargo build`, `cargo test` and `cargo clippy` with default features neither build nor require it.
- `pnpm build:release` and the Dockerfile build `--bin palmyra` only. The fixture is not in the release build, not copied into the production image, not a `palmyra` subcommand and not an HTTP route.
- It runs only while the release container is stopped, against a copy of `/data`. It acquires the same exclusive data-directory lock as the operator commands, so it refuses a directory that a server or another command owns.
- It requires an existing migrated database and loads the real `instance.key`.
- It writes through `SettingsService::write_setting` inside `SettingsService::update_group`. Setting keys are checked against the settings registry, value types are checked, secrets would be sealed with the instance key, and the settings snapshot is rebuilt by the same code the server runs. The fixture does not duplicate any validation.
- It contains no raw SQL.
- It fails when the SQLite write-ahead log cannot be fully checkpointed, so a copy handed back to the release container is always complete.
- It prints no secret. The SMTP sink is unauthenticated and stores no credential.

The interface is two typed subcommands. The setting keys each one writes are fixed in the source; nothing is caller-supplied.

| Subcommand | Effect |
| --- | --- |
| `smtp-sink --host H --port P --from-email E` | `smtp_enabled = true`, `smtp_security = none`, `smtp_no_auth = true`, host, port and sender address. |
| `two-factor-required true\|false` | `two_factor_required`. |

There is no `set-setting`, no SQL, no table or column names and no generic key/value input, and none may be added. A new precondition needs a new typed subcommand, and only when the test cannot reach it through the product.

## Lifecycle

The fixture is not a substitute for the product surface. SMTP and the two-factor policy can also be set on the admin settings page (`/admin/settings`) and through the admin API; new E2E tests use that surface whenever practical.

## Applying it to the release container

`tests/e2e/support/instance.ts` (`applyInstanceFixture`):

1. stops the release container;
2. copies `/data` out with `docker compose cp`;
3. runs the fixture on the copy through `PALMYRA_DATA_DIR`;
4. empties the volume and copies the prepared directory back through the `data-seed` helper service;
5. restores ownership to `10001:10001`;
6. starts the same release image again.

The release container and the fixture never own the same database at the same time. `instance.key` travels with the copy. Uploaded files live in the separate `palmyra-files` volume mounted at `/files` (`tests/e2e/compose.yml`); the fixture copy covers only `/data` and leaves that volume untouched.

## Building and host requirements

`tests/e2e/run.sh` compiles the fixture on the host with `cargo build --locked --package palmyra-server --features e2e-fixture --bin palmyra-e2e-fixture` and exports `PALMYRA_E2E_FIXTURE_BIN`. The machine that runs the E2E suite therefore needs the Rust toolchain from `rust-toolchain.toml`, in addition to Node.js 24, Docker and Docker Compose. CI jobs that run `test:container` install it. Rust is never added to the release image.

## Topology

`tests/e2e/compose.yml` adds two E2E-only services next to `palmyra`: `smtp-sink` (Mailpit, pinned by `PALMYRA_E2E_SINK_IMAGE`, plain SMTP on `smtp-sink:1025`, HTTP API published on `127.0.0.1:${PALMYRA_E2E_SINK_PORT:-8025}`) and `data-seed` (busybox, used only to replace and chown the data volume). Neither belongs to any production topology. `run.sh` uses a unique compose project per run and `down --volumes` on exit, so every run starts with an empty sink and a fresh data volume; the reset test also clears the sink before it starts.

## Black-box rule and token delivery

The fixture prepares preconditions and is never an assertion oracle. After the container starts, Playwright uses the browser, the real HTTP API and the SMTP sink only. It never reads capability material from the instance.

The reset test drains the durable outbox with the shipped `palmyra jobs run-once --kind email.send` (server stopped for exclusive access), which sends through the real `SmtpTransport`. The test reads the message from the sink and follows the delivered link. Reset and invite tokens are never taken from SQLite, the outbox, fixture output or logs.

## Release artifact purity

`tests/container/smoke.sh` asserts that the image contains no `e2e-fixture` file, that `palmyra --help` lists no fixture command and that `/openapi.json` mentions no fixture. `tests/snapshots/public_routes.txt` is the route snapshot and contains no fixture route.

## Mock identity provider

The OIDC browser tests need a real OIDC round trip without a real provider. `tests/e2e/support/mock-idp/server.mjs` is a dependency-free Node server (`PALMYRA_E2E_IDP_IMAGE`, default `node:24-bookworm-slim`; `run.sh` copies the script into the created container with `compose cp`, like the fixture data, so no bind mount of the checkout is required) that serves discovery, JWKS, `/authorize`, `/token` and `/userinfo`. It signs RS256 ID tokens, checks S256 PKCE and the client secret, and approves every authorization request immediately for the identity it was last told about. A small control surface (`/__control/identity`, `/deny-next`, `/authorizations`, `/reset`) lets the test choose the identity, force one denial and read back what the authorization requests carried (`prompt`, `max_age`, PKCE method, nonce).

The `mock-idp` compose service shares the `palmyra` network namespace (`network_mode: service:palmyra`) and port 9100 is published next to 5487. The issuer is therefore `http://127.0.0.1:9100` for the browser and for Palmyra's own outbound HTTP client alike, which satisfies the loopback-only plain-HTTP rule for provider URLs without any production bypass. `withPalmyraStopped` restarts the service after Palmyra restarts because its namespace is tied to the Palmyra container.

Providers, the lowered recent-auth window and the second provider are created through the supported admin HTTP API with a logged-in admin session; no database access and no new fixture subcommand is involved. The mock never ships in the release image.

## Finalization pause hook

The same `e2e-fixture` feature also compiles one test seam into the `palmyra` binary itself: when `PALMYRA_E2E_FINALIZE_PAUSE_AT` names a finalization point (`dispatched`, `claimed`, `staging_synced`, `measured`, `mime_resolved`, `intent_committed`, `before_place`, `after_place`, `before_commit`, `after_commit` or `before_cleanup`) and `PALMYRA_E2E_FINALIZE_PAUSE_FILE` names a path, the finalizer writes that point's name to the file and parks there forever. `apps/server/tests/it_finalize_process.rs` uses it to `SIGKILL` the real process at a controlled boundary and to prove the restart recovery. It is read only from the environment of a process built with the feature, it changes no behaviour when the variables are absent, and neither the release build nor the Dockerfile enables the feature, so the production binary contains no trace of it. It holds four tests; three carry `e2e_fixture` in their names, and the whole binary runs in the fixture step of the Rust CI job (see below).

The S3 half of the same seam: `apps/server/tests/it_s3_finalize_process.rs` starts a real MinIO container (`apps/server/tests/support/minio.rs`), runs the real `palmyra` against it with `PALMYRA_STORAGE_PROVIDER=s3`, uploads generated parts through real presigned `PUT`s, calls `complete`, lets the finalizer pause at `before_commit` (the provider has already completed the upload, the metadata is not committed), `SIGKILL`s the process, restarts it on the same data directory and the same bucket and verifies exactly one file, one active object, one `used_bytes` increment, one settlement, one `FILE_UPLOADED` event, the recorded final identity, the exact SHA-256 of the object and idempotency across another restart. Its test name carries `e2e_fixture`, so it runs in the same CI step.

## S3 reaper pause hook

The same `e2e-fixture` feature compiles one more seam into the `palmyra` binary: when `PALMYRA_E2E_S3_REAPER_PAUSE_AT` names a reaper point (`expire_discovered`, `before_provider_abort`, `orphan_before_abort` or `scan_page_read`) and `PALMYRA_E2E_S3_REAPER_PAUSE_FILE` names a path, the S3 reaper writes the point's name to the file and parks there forever. It is read only from the environment of a process built with the feature, changes nothing when the variables are absent and is absent from the release build. `apps/server/tests/it_s3_reapers_process.rs` uses `before_provider_abort` to `SIGKILL` the real process after the reaper's terminal commit and before `AbortMultipartUpload`, restarts it on the same data directory and bucket, and checks with an independent `mc ls --incomplete` oracle that the provider upload is gone, with exactly one quota settlement and no file or storage object.

Making the upload "due" is not done through a fixture: this is a Rust integration process test, not a browser E2E and not the offline fixture binary, so the rule against writing to `palmyra.db` does not apply to it. Like `it_tus_crash.rs`, the process is stopped, one row's `expires_at` is set in the past, and the process is restarted so that its own startup reconciliation and job runtime do the work with the real code paths. No hook, endpoint, environment variable or clock offset exists for time travel.

## S3 presigned-GET switch

The same `e2e-fixture` feature compiles one more seam: when `PALMYRA_E2E_S3_PRESIGNED_GET=off`, the S3 provider is built with `supports_presigned_get = false`, so `GET /api/v1/files/{id}/content` streams through the server instead of answering `302`. No shipped provider profile forbids presigned `GET`, so this is the only way a process test reaches the bounded `GetObject` relay against a real MinIO. It is read only from the environment of a binary built with the feature, changes nothing when absent and is absent from the release build. `apps/server/tests/it_download_s3_proxy_process.rs` uses it; its tests carry `e2e_fixture` in their names.

## CI

The Rust job in `.github/workflows/pr.yml` runs the fixture tests in their own step:

```sh
cargo nextest run --locked --profile ci --features e2e-fixture -E 'test(e2e_fixture) | binary(it_finalize_process)'
```

That selects every test whose name contains `e2e_fixture` (in `it_finalize_process.rs`, `it_s3_finalize_process.rs`, `it_s3_reapers_process.rs`, `it_download_s3_proxy_process.rs`, `it_directory_tree_s3_process.rs` and the fixture's own unit tests) plus every test of `it_finalize_process`.
