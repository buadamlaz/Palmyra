# Palmyra

Palmyra is a self-hosted file-sharing server: upload and organize files, share
them through expiring, revocable links, and receive files from others through
reverse shares. It ships as a single Rust binary with an embedded web
interface, stores its data in SQLite, and keeps files on local disk or in
S3-compatible storage.

Palmyra continues [Palmr](https://github.com/kyantech/Palmr), which its author
archived in 2026. It builds on Palmr's unreleased v4 rewrite. See
[Acknowledgements](#acknowledgements).

> **Status: under active development, not ready for production use.**
> Accounts, administration, storage and the upload and download engine are
> complete. Share links, reverse shares and the file browser are in progress.

## Goals

- **Secure by default.** No known advisories in any dependency, checked on
  every change. Memory-safe server with `unsafe` forbidden, CSRF protection,
  rate limiting, session revocation and an audit log.
- **Fast and light.** One process, one port, one data directory. A
  distroless, non-root container image with no shell.
- **Stable.** Every change passes formatting, lint, about 2,900 server tests,
  850 web tests, a third-party TUS client suite and a container smoke test
  before it reaches `main`.
- **Simple to run.** Works with no configuration; every setting has a safe
  default.

## Features

| Area | State |
|---|---|
| First-run setup, sign-in, password reset, invitations | Ready |
| Two-factor authentication (TOTP), trusted devices | Ready |
| Single sign-on (OpenID Connect / OAuth 2.0 providers) | Ready |
| Users, roles and storage quotas | Ready |
| Branding and instance settings | Ready |
| Resumable uploads (TUS 1.0, S3 multipart), ZIP downloads, previews | Ready (server) |
| File and folder browser | In progress |
| Share links (password, expiry, download limit) | In progress |
| Reverse shares (upload-only links) | In progress |
| Email notifications | Planned |

## Run with Docker

```sh
docker build -t palmyra .
docker run -d --name palmyra -p 5487:5487 -v palmyra-data:/data palmyra
```

Open <http://localhost:5487> and create the first administrator account.
When Palmyra is reached through a domain or a reverse proxy, set
`PALMYRA_BASE_URL` (for example `https://files.example.com`) and
`PALMYRA_TRUST_PROXY`.

All settings are listed in
[docs/operator/configuration.md](docs/operator/configuration.md). Backups and
recovery are described in [docs/operator](docs/operator).

## Build from source

Requirements: Rust (the version pinned in `rust-toolchain.toml`), Node.js 24
and pnpm.

```sh
pnpm install --frozen-lockfile
pnpm build:release              # builds the web app, then the server
./target/release/palmyra
```

The server embeds the web app at compile time, so build the web app before
the server. Development notes and the quality gates are in
[docs/development](docs/development).

## Coming from Palmr v3

Palmyra is a clean install. It does not read Palmr v3 databases, users,
files, shares or settings. A migration tool may be added before version 1.0.

## Security

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/buadamlaz/Palmyra/security/advisories/new),
not through public issues.

## Acknowledgements

Palmyra is based on [Palmr](https://github.com/kyantech/Palmr), created by
Daniel Luiz Alves and Kyantech. The server, the web interface and most of the
tests come from Palmr's v4 rewrite. See [NOTICE](NOTICE) for details.

## License

[GNU Affero General Public License v3.0 only](LICENSE) (AGPL-3.0-only).
If you run a modified version of Palmyra as a network service, you must offer
its source code to the users of that service.
