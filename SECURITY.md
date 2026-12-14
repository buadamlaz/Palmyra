# Security Policy

Palmyra stores and shares other people's files, so security reports are taken
seriously and handled before any other work.

## Supported versions

Palmyra is pre-1.0. Only the latest minor release receives security fixes.

| Version | Supported |
|---|---|
| 0.1.x | ✅ |
| Palmr v3 and earlier (kyantech/Palmr) | ❌ archived upstream, not maintained here |

Fixes ship as a new patch release and a new image on
`ghcr.io/buadamlaz/palmyra`. Always run the latest tag of your minor version.

## Reporting a vulnerability

**Please do not open a public issue, discussion or pull request for a
security problem.**

Report it privately through GitHub:
[**Report a vulnerability**](https://github.com/buadamlaz/Palmyra/security/advisories/new)
(Security tab → Advisories → Report a vulnerability).

Helpful details:

- the Palmyra version or image digest, and how it is deployed (Docker, reverse
  proxy, Cloudflare Tunnel, local or S3 storage);
- what an attacker can do and what they need first (an account, a share link,
  network access);
- steps or a proof of concept to reproduce it;
- any fix or mitigation you suggest.

## What to expect

Palmyra is maintained by a small team, and these targets are best effort:

- **Acknowledgement** within 7 days.
- **Assessment** (confirmed or not, and severity) within 14 days.
- **Fix** as soon as possible; critical issues come before all other work.
- A **GitHub security advisory** (with a CVE where it applies) is published
  together with the fixed release. You are credited unless you ask not to be.

Please give us a reasonable chance to release a fix before you disclose the
issue publicly. We will keep you informed while we work on it.

## Scope

In scope: this repository (server, web app, container image and release
workflows).

Out of scope:

- Palmr v3 and the kyantech/Palmr images;
- problems that need an already compromised host, container or administrator
  account;
- an instance exposed without TLS or with a misconfigured reverse proxy,
  where the documentation says otherwise (see `docs/operator`);
- missing hardening headers or rate limits without a demonstrated impact;
- denial of service through sheer traffic volume.

If you are unsure whether something is in scope, report it anyway.
