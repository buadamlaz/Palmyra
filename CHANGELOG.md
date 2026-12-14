# Changelog

All notable changes to Palmyra are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Before 1.0, a minor release (0.x.0) may change the data format: back up your
`/data` volume before upgrading.

## [Unreleased]

### Added

- `SECURITY.md`: supported versions and how to report a vulnerability privately.
- `CHANGELOG.md`.

## [0.1.0] - 2026-12-13

The first release of Palmyra, the continuation of
[Palmr.](https://github.com/kyantech/Palmr) built on its unreleased v4 rewrite
(Rust + React), keeping the look of Palmr v3.

### Added

- Single Rust server (Axum + Tokio, `unsafe` forbidden) with the web app
  embedded; SQLite in WAL mode with integrity checks and online backups.
- Resumable, chunked uploads over TUS 1.0 or S3 multipart.
- Folder and selection downloads as one streamed ZIP (ZIP64).
- Public address plus local network access; requests for unknown hosts are
  refused (DNS-rebinding protection).
- Works behind Cloudflare Tunnel, Caddy and nginx, with trusted-proxy
  detection for visitor addresses.
- Sign-in with password, TOTP two-factor (backup codes, trusted devices) and
  OpenID Connect / OAuth 2.0 providers; password sign-in can be turned off.
- Shares with expiry, password and download limits; receive links with file
  type and size limits and a full-screen layout.
- Local disk or any S3-compatible storage.
- Administration: users and invites, quotas, SMTP email, identity providers,
  security settings, branding.
- Light and dark themes, 23 languages including right-to-left.
- Container image `ghcr.io/buadamlaz/palmyra` for `linux/amd64` and
  `linux/arm64`: distroless, non-root (UID 10001), built-in health check,
  build provenance and SBOM, about 100 MB.

### Notes

- Palmyra is a clean install: it does not read Palmr v3 databases, users,
  files or settings.
- Files are downloaded, never previewed or rendered by the server.

[Unreleased]: https://github.com/buadamlaz/Palmyra/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/buadamlaz/Palmyra/releases/tag/v0.1.0
