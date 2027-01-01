# Changelog

All notable changes to Palmyra are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.8.1] - 2027-01-01

### Fixed

- The logo in the server log reads "Palmyra".

### Security

- Development tools no longer use `minimatch` versions with known advisories. The released server never contained them.

## [0.8.0] - 2026-12-19

### Added

- Bot protection in the Security settings: Cloudflare Turnstile or Google reCAPTCHA v2 on sign-in, forgot password, receive links and, if wanted, share passwords. `palmyra admin disable-captcha` switches it off from the host.
- The SEO section has a field for a Google Analytics measurement ID. Only visits to the home page are counted.

### Fixed

- Addresses in the page head (canonical link, link card) are written plainly instead of with `&#x2f;`, and so are the links in emails.
- Emails list each file name on its own line and no longer write `[.]` in names such as `backup.zip`.
- On a narrow screen the buttons under High-impact actions on the user page stay on the right.
- The audit log shortens long IPv6 addresses (the full one shows on hover) and gives the room to events and targets.

## [0.7.0] - 2026-12-18

### Added

- Administrators can delete a user from the user's page. Two confirmations come first; the second lists the files, folders and links that go with the account.
- Settings have an SEO section: page title, description, Google verification code, and whether search engines may list the home page and the share pages.
- Links to the site and to shares show a cover image in chat and social apps. Administrators can upload their own; any picture is cropped and converted.

### Changed

- Search engines no longer list share pages unless an administrator allows it. Password-protected shares, receive links, sign-in and admin pages and the content of files are never listed.
- The site description moved from General to SEO.

### Fixed

- The browser tab, search results and link cards use the configured name and description.
- Link cards also appear in apps that do not ask for HTML explicitly.
- `/robots.txt` is a real file.
- While an account is deactivated, its expired shares no longer delete their files.
- The deactivation text says that shares and receive links stay closed until the account is reactivated.

## [0.6.2] - 2026-12-17

### Added

- Shares can email their owner when files are downloaded. Downloads close together arrive in one email.
- Shares can delete their files when they expire. Files that another unexpired share also offers are kept.
- Share links show a card with the share's name, file count, size and expiry when pasted into chat and social apps. Password-protected shares show only that they need a password.

### Fixed

- The file tables in share and receive link details have the same frame as the other tables.

## [0.6.1] - 2026-12-17

### Changed

- Receive links show upload progress like the files dialog: each file with its status and percentage, and a footer with the amount sent, the speed and the time left. Uploaders can cancel a file.
- The SMTP test email uses the same design as the other emails and lists the settings it was sent with. The password is never included.
- Share and receive link details share one layout: figures in a row of cards, dates on one line, the files in a table and the email list folded away. Shares show their file count and total size, folders their size and file count, and shared items can be downloaded.
- Links are paused and resumed instead of disabled and enabled.
- The share dialog folds its options into sections, like the receive link dialog.

### Fixed

- The README, security policy and guide name the current release again.

## [0.6.0] - 2026-12-16

### Added

- An audit log for administrators: who did what, when and from where, with search and filters by event type, result and date.

### Changed

- The logo and setup code box in the server log are plain text, so container panels show them as cleanly as a terminal.
- Uploads are sent in 90 MiB parts instead of 32 MiB, so a fast connection pauses less between parts.

## [0.5.0] - 2026-12-16

### Added

- Allowed IP addresses (`PALMYRA_ALLOWED_IPS` or Settings → General): the IP addresses and networks Palmyra can be opened at, such as a home network or a Tailscale network. Empty allows every address.
- The setup wizard asks for a one-time setup code printed in the server log (or set with `PALMYRA_SETUP_CODE`), so nobody else can claim a freshly installed server.
- The server log starts with the logo on every start; while setup is open, the setup code follows in a box.
- Profile pictures from sign-in providers (Google, GitHub, Discord and others) are shown in the account menu.
- One guide for installing, setting up and running Palmyra: `docs/GUIDE.md`.

## [0.4.0] - 2026-12-16

### Added

- Uploaded files have their own volume, `/files` (`PALMYRA_FILES_DIR`), so they can live on another disk than the database. Palmyra does not start if this volume is missing or belongs to another installation.

### Changed

- Uploaded files are no longer kept in `/data`.

### Fixed

- The upload list on a receive link no longer shows a scrollbar when there is nothing to scroll.

## [0.3.1] - 2026-12-15

### Added

- Security notices: the account owner gets an email when their password
  changes, two-step verification is turned on or off, or their sessions are
  signed out.
- Settings → General: "Show the logo in emails" carries the site logo inside
  every email.

### Changed

- Emails have a new design, with dark mode and phone layouts.
- Design improvements: the receive page header and footer now match the home
  page, and the language and theme menus read correctly over the photo.

### Fixed

- The focus ring of form fields is no longer cut off at the edges of dialogs.

## [0.3.0] - 2026-12-15

### Added

- Folder upload: "Add folder" and folder drag and drop keep the folder tree,
  on receive links and in My Files. Received folders keep their tree in the
  ZIP download and when moved to My Files.
- Settings → Backup: back up the database and instance key now, or daily,
  weekly or monthly with a number of backups to keep; download or delete them.

### Changed

- Upload area: a compact drop zone with "Add files" and "Add folder"; the
  chosen files are listed in a fixed-height, scrolling list.
- Received files: "Copy to My Files" is replaced by "Move to My Files" and
  "Move all". Nothing is copied; the link's limits still count moved files.
- Receive link full background: today's Bing picture, or the default photo
  when it cannot be fetched. The form sits on a solid card.
- Link names start and end with a letter or digit.
- Expired sign-in tokens, finished jobs and unused stored files are now
  cleaned up automatically.

### Removed

- Unused code and the unused embed-link table.

## [0.2.0] - 2026-12-14

### Added

- Public home page at `/`; an administrator can turn it off.
- Two-step setup: the server first, then the administrator account. It opens
  in the browser's language.
- Language and theme menus on public pages.
- Signed container images (cosign) with a built-in dependency list
  (`cargo auditable`).
- `SECURITY.md` and `CHANGELOG.md`.

### Changed

- Receive page: full-screen layout with one header and footer; each limit is
  shown on its own.
- One style for dialogs, page headers, tables and empty values across the app.
- Dependencies updated.

### Fixed

- Sessions show the visitor's IP address.
- A renamed file gets the icon of its new type.
- "Open upload page" opens on the address you are using.
- Accessible names for icon buttons; user text stays isolated in
  right-to-left languages.

### Security

- "Hide version" also hides it on `/health` and `/openapi.json`.
- Reserved names such as `admin` cannot be used as link aliases.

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

[Unreleased]: https://github.com/buadamlaz/Palmyra/compare/v0.8.1...HEAD
[0.8.1]: https://github.com/buadamlaz/Palmyra/compare/v0.8.0...v0.8.1
[0.8.0]: https://github.com/buadamlaz/Palmyra/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/buadamlaz/Palmyra/compare/v0.6.2...v0.7.0
[0.6.2]: https://github.com/buadamlaz/Palmyra/compare/v0.6.1...v0.6.2
[0.6.1]: https://github.com/buadamlaz/Palmyra/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/buadamlaz/Palmyra/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/buadamlaz/Palmyra/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/buadamlaz/Palmyra/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/buadamlaz/Palmyra/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/buadamlaz/Palmyra/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/buadamlaz/Palmyra/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/buadamlaz/Palmyra/releases/tag/v0.1.0
