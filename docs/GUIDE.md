# Palmyra Guide

Everything needed to install, set up, run and recover Palmyra, in one place.
Each section stands on its own; the [FAQ](#faq) at the end answers the common
questions with links into the sections.

## Contents

1. [Install](#install)
2. [First-run setup](#first-run-setup)
3. [Addresses and network access](#addresses-and-network-access)
   - [The public address](#the-public-address)
   - [Allowed IP addresses](#allowed-ip-addresses)
   - [Extra local names](#extra-local-names)
   - [Reverse proxies and tunnels](#reverse-proxies-and-tunnels)
   - [Visitor addresses](#visitor-addresses)
   - [When you see 421](#when-you-see-421)
4. [Settings](#settings)
5. [Users](#users)
6. [Shares](#shares)
7. [Audit log](#audit-log)
8. [Environment variables](#environment-variables)
9. [Storage](#storage)
   - [Files directory](#files-directory)
   - [S3 storage](#s3-storage)
10. [Backup and restore](#backup-and-restore)
11. [Recovery](#recovery)
12. [Background jobs](#background-jobs)
13. [Startup failures and warnings](#startup-failures-and-warnings)
14. [FAQ](#faq)

## Install

Palmyra runs as one container with two volumes:

| Volume | Holds | Notes |
|---|---|---|
| `/data` | the database, settings, `instance.key` and backups | best on a fast disk |
| `/files` | the uploaded files | can be another, larger disk |

### docker run

```sh
docker run -d \
  --name palmyra \
  --restart unless-stopped \
  -p 5487:5487 \
  -v palmyra-data:/data \
  -v palmyra-files:/files \
  ghcr.io/buadamlaz/palmyra:latest
```

### Docker Compose

```yaml
services:
  palmyra:
    image: ghcr.io/buadamlaz/palmyra:latest
    container_name: palmyra
    restart: unless-stopped
    ports:
      - "5487:5487"
    environment:
      # The address people use to reach Palmyra. Every link it builds uses it.
      PALMYRA_BASE_URL: https://files.example.com
    volumes:
      - palmyra-data:/data
      # Uploaded files, for example on a second disk: /mnt/disk2/palmyra:/files
      - palmyra-files:/files

volumes:
  palmyra-data:
  palmyra-files:
```

```sh
docker compose up -d
```

### Container panels (CasaOS, Dockly, Portainer, Unraid, TrueNAS)

Create a container from `ghcr.io/buadamlaz/palmyra:latest` and set:

- a port: container port `5487` to any host port;
- two volumes: a host folder at `/data` and a host folder at `/files`;
- environment variables as needed, for example `PALMYRA_BASE_URL`.

### Things to know

- The image is distroless and runs as UID `10001` with no shell. A host folder
  mounted at `/data` or `/files` must be writable by that user:
  `chown -R 10001:10001 /mnt/disk2/palmyra`.
- `docker ps` shows `healthy` once Palmyra is ready (built-in health check).
- Palmyra refuses to start when `/files` is not mounted or belongs to another
  installation, instead of running without your files. See
  [Files directory](#files-directory).
- Images are published for `amd64` and `arm64`. Tags: `latest` (newest
  release), `0.8` (newest 0.8.x), `0.8.0` (exactly that release).

## First-run setup

Open Palmyra in a browser. Until the first administrator exists, every page
leads to the setup wizard.

### Setup code

Whoever finishes the setup wizard becomes the administrator. So the wizard
asks for a **setup code** that only the person running the server can read:
it is printed in the server log at every start while setup is open, in a box
under the logo:

```text
╔════════════════════════════════════════════════╗
║ SETUP CODE                                     ║
║                                                ║
║     ABCD-EFGH-JKLM                             ║
║                                                ║
║ Enter this code in the setup wizard.           ║
║ A new code is made on every restart            ║
║ until setup is done.                           ║
╚════════════════════════════════════════════════╝
```

Read it with `docker logs palmyra`, or in your container panel's log view. The
logo and the box are written to stderr on every start (the box only while
setup is open). The code is also in the JSON log on stdout, as the `message`
of a `WARN` entry; search the log for `setup code`.

- Case, dashes and spaces do not matter: `abcd efgh jklm` works.
- The code changes on every restart until setup is done.
- To choose the code yourself, set `PALMYRA_SETUP_CODE` (8–64 letters and
  digits). Palmyra then never prints it.
- After setup the code is no longer used; the variable can be removed.

### The wizard

1. **Instance:** setup code, instance name, language and, optionally, the
   public address (see [The public address](#the-public-address)).
2. **Administrator account:** name, username, email and password.

Before setup is done, Palmyra answers on every address, so a new server can be
set up wherever it is reached. The address checks of the next section start
once setup is done.

## Addresses and network access

Palmyra knows two kinds of address and decides by the `Host` header, the
address typed in the browser:

- **The public address**, for example `https://files.example.com`. Every link
  Palmyra builds (shares, receive links, emails, invites, password resets,
  SSO) uses it.
- **Local addresses**: `localhost`, IP addresses such as
  `http://192.168.1.18:5487` or a Tailscale address, and the
  [extra local names](#extra-local-names). People on your network can work at
  full speed on a local address while shared links point at the public one.

A request for any other address is refused with `421 Misdirected Request`.
This stops DNS rebinding: someone pointing their own domain at your server
gets nothing.

| Typed in the browser | Result |
|---|---|
| the public address | always opens |
| `localhost`, `127.0.0.1`, `::1` | always open |
| an IP address | opens if it is in the [allowed IP addresses](#allowed-ip-addresses) (empty list: every IP address) |
| a name such as `palmyra.lan` | opens if it is an [extra local name](#extra-local-names) |
| anything else | `421` |

All three settings are in **Settings → General → Public address**. A change
applies to the next request, without a restart, and is recorded in the audit
log. When a change would refuse the address you are using right now, Settings
asks before saving.

### The public address

Set it in the setup wizard, in **Settings → General → Public address**, or
with `PALMYRA_BASE_URL`.

- In Settings, give the scheme, host and optional port:
  `https://files.example.com`, `http://192.168.1.18:5487`. No path.
- Plain `http` is accepted only for a private IP address or a local name
  (`localhost`, a name without a dot, or one ending in `.lan`, `.local`,
  `.home.arpa`, `.internal` or `.localdomain`). Anything on the internet needs
  `https`.
- `PALMYRA_BASE_URL` may also carry a path, for Palmyra served under a
  sub-path such as `https://example.com/files`.
- Unset, links use `http://localhost:<port>` and the log warns
  (`STARTUP_BASE_URL_DEFAULTED`).
- While `PALMYRA_BASE_URL` is set, it wins and the field is locked.

### Allowed IP addresses

*Allowed IP addresses* decides at which IP addresses Palmyra can be opened:
your home network, a Tailscale network, or one address of the server. Set it
in **Settings → General → Public address → Allowed IP addresses**, or with
`PALMYRA_ALLOWED_IPS`. Empty (the default) allows every IP address.

#### What the list checks

The list is compared with the address **typed in the browser**, the server
part of `http://192.168.1.18:5487`, not with the address of the device that
connects. With the list `192.168.1.0/24`:

| Typed in the browser | Result |
|---|---|
| `http://192.168.1.18:5487` | opens (`192.168.1.18` is in `192.168.1.0/24`) |
| `http://100.100.53.10:5487` (Tailscale) | `421` |
| `https://files.example.com` (the public address) | always opens |
| `http://localhost:5487` | always opens |

So the list names **the server's own addresses**, or networks that contain
them. Every device that can reach such an address can open Palmyra. To keep
devices out, use your router, firewall or Tailscale ACLs: the list is not a
firewall.

A common mistake is to list your own computer's address (`192.168.1.25/32`)
to let only that computer in. That refuses the server's address for everyone,
you included.

#### Writing entries

| Entry | Covers |
|---|---|
| `192.168.1.0/24` | `192.168.1.0`–`192.168.1.255`: a typical home network |
| `192.168.0.0/16` | every `192.168.x.x` address |
| `10.0.0.0/8` | every `10.x.x.x` address |
| `100.64.0.0/10` | every Tailscale address (`100.64.0.0`–`100.127.255.255`) |
| `100.100.53.0/24` | one part of a Tailscale network |
| `192.168.1.18/32` | only `192.168.1.18` |
| `192.168.1.18` | the same as `192.168.1.18/32` |
| `fd00::/8` | IPv6 unique local addresses |
| `fd12:3456::10` | one IPv6 address (`/128`) |
| `0.0.0.0/0,::/0` | every address: the same as an empty list |

- Up to 32 entries. In Settings type each one and press Enter or a comma; in
  `PALMYRA_ALLOWED_IPS` separate them with commas.
- Host bits are dropped: `192.168.1.18/24` is saved as `192.168.1.0/24`.
  Duplicates are removed.
- Names, `/33` and ranges such as `192.168.1.1-192.168.1.50` are refused.
- IPv4 entries do not cover IPv6 addresses. If you open Palmyra at an IPv6
  address, add an IPv6 entry too.

#### Examples

**Home server reached through Cloudflare, the LAN and Tailscale.** The
server's LAN address is `192.168.1.18`, its Tailscale address
`100.100.53.10`, the public address `https://files.example.com`:

```text
192.168.1.0/24, 100.100.53.0/24
```

The public address opens through the tunnel; `http://192.168.1.18:5487` and
`http://100.100.53.10:5487` open directly, at full network speed. Any other
IP or domain pointed at the server gets `421`.

**Only the server's exact addresses:**

```text
192.168.1.18/32, 100.100.53.10/32
```

Narrower than whole networks: a second address the server gets later (another
network card, a Docker network, a VPN) stays refused. If the router may give
the server a new LAN address, reserve it in the router (DHCP reservation) or
list the whole network.

**Only the public address.** To allow no IP address at all, list one that is
never used, such as `192.0.2.1/32` (reserved for documentation). Palmyra then
opens only at the public address, `localhost` and the extra local names.

**A server on the internet (VPS).** With `https://files.example.com` as the
public address, limit the IP addresses to the VPN you manage it through:

```text
10.8.0.0/24
```

Opening the server at its bare internet IP (`http://203.0.113.7:5487`) then
returns `421` instead of a sign-in page over plain `http`.

#### In the environment

`PALMYRA_ALLOWED_IPS` wins over the setting. While it is set, the field in
Settings is locked and shows its value. Remove the variable and restart to let
the setting decide again.

```yaml
    environment:
      PALMYRA_BASE_URL: https://files.example.com
      PALMYRA_ALLOWED_IPS: 192.168.1.0/24,100.100.53.0/24
```

#### Plain http and the warning in the log

On a local address Palmyra works over plain `http`. The first time it is
opened over plain `http` at an IP address outside the private ranges (`10.x`,
`172.16–31.x`, `192.168.x`, `fc00::/7`), it logs one warning: passwords and
cookies cross that network unencrypted.

Tailscale addresses (`100.64.0.0/10`) are outside the private ranges, so
opening Palmyra over Tailscale logs this warning once. Tailscale encrypts the
traffic itself, so it can be ignored there. On any other public IP, use the
public `https` address or narrow the list.

### Extra local names

Names such as `palmyra.lan` or `nas.tailnet.ts.net` that reach the server on
your network. Up to 10, in **Settings → General → Public address → Extra
local names**. A name that is neither the public address nor in this list is
refused with `421`. The allowed IP addresses do not apply to names.

### Reverse proxies and tunnels

The one rule for a proxy: **pass the browser's `Host` on unchanged.** If your
proxy cannot, Palmyra also accepts the original host from `X-Forwarded-Host`,
but only from a proxy it trusts (see [Visitor addresses](#visitor-addresses))
and only when it is exactly the public host.

**Cloudflare Tunnel** keeps `Host` by default:

```yaml
ingress:
  - hostname: files.example.com
    service: http://palmyra:5487
  - service: http_status:404
```

Do not set `httpHostHeader` to anything but your public host.

**Caddy** keeps `Host` by default:

```caddyfile
files.example.com {
    reverse_proxy palmyra:5487
}
```

**nginx** replaces `Host` unless told otherwise, and must not buffer uploads:

```nginx
server {
    listen 443 ssl;
    server_name files.example.com;

    client_max_body_size 0;          # uploads are chunked; no limit here
    proxy_request_buffering off;

    location / {
        proxy_pass http://palmyra:5487;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_set_header X-Forwarded-Host $host;
    }
}
```

A tunnel limits upload speed to what the tunnel carries. On your own network,
open Palmyra at its local address for full speed; shared links keep using the
public address.

### Visitor addresses

Sign-in protection and rate limits count per visitor address. With the
default `PALMYRA_TRUST_PROXY=auto` Palmyra finds it without setup:

- A direct connection (port forwarding, or the local network) is the visitor
  itself.
- A connection from Cloudflare's published edge ranges carries the visitor in
  `CF-Connecting-IP`.
- A connection from a private address asking for the public host is a tunnel
  connector (`cloudflared`) or a proxy on your network; the visitor is
  `CF-Connecting-IP`, else the last `X-Forwarded-For` entry.

Requests on a local address always count as the device that sent them.
Someone inside your network who connects directly and names the public host
can still choose the address they appear from. To rule that out, set
`PALMYRA_TRUST_PROXY` to the exact address of your proxy, for example
`172.20.0.10` (a fixed address of the `cloudflared` container); `off` never
reads forwarded headers. There is no trust-all mode: `all`, `*`, `0.0.0.0/0`
and `::/0` are rejected.

### When you see 421

The log says, at most once a minute, with the host it received:

```text
request refused with 421: the Host is neither the public address nor a local one
```

Usually one of:

- The proxy does not pass `Host` on (nginx without
  `proxy_set_header Host $host`).
- The public address does not match the domain you open (a typo, `www.`
  missing, a different port).
- You opened an IP address that is not in the allowed IP addresses, or a name
  that is not an extra local name.

Locked out? See [Network settings lock you out](#network-settings-lock-you-out).

## Settings

Administrators find these under **Settings**, in sections: General, SEO,
Email, Identity providers, Security, Quotas and Backup. Each card saves on its own
and applies without a restart. Every change is recorded in the audit log.

### General

Three cards: **General**, **Logo** and **Public address**.

| Setting | Default | What it does |
|---|---|---|
| Instance name | `Palmyra` | Shown in the browser tab, emails and public pages. |
| Default language | from setup | Language for visitors and new users. |
| Show the Palmyra version number | on | Shows the version in the footer. |
| Show "Powered by Palmyra" | on | Footer credit on public pages. |
| Show the logo in emails | on | Embeds the logo in emails. |
| Show the home page | on | Off: the site address opens the sign-in page. |

**Logo:** PNG, JPEG or WebP up to 1 MiB, square works best. It is shown in the
sidebar, on sign-in pages and public links, and used as the favicon. Restore
puts the Palmyra logo back.

**Public address:** the public address, allowed IP addresses and extra local
names. See [Addresses and network access](#addresses-and-network-access).

### SEO and link card

How the site looks in search results and when its links are sent.

| Setting | Default | What it does |
|---|---|---|
| Title | empty | The title of the site in the browser tab, search results and link cards. Empty uses the instance name. |
| Description | `Self-hosted file transfer` | The text below the title. Share links show their own [link card](#link-card). |
| Google verification code | empty | Proves to Google Search Console that the site is yours. Choose the "HTML tag" method there and enter only the code inside `content="..."`. |
| Google Analytics measurement ID | empty | Counts visits to the home page with Google Analytics 4. Enter the ID that starts with `G-`, not the whole tag. |
| Home page: list in search, follow links | on, on | Search engines may list the home page and follow its links. When **Show the home page** is off, the address opens the sign-in page and is never listed. |
| Share pages: list in search, follow links | off, off | Search engines may list share pages. A listed share can be found by anyone by its name, so leave this off unless your shares are public on purpose. |

Password-protected, paused, expired and used-up shares, receive links, sign-in
and admin pages and the content of files are closed to search engines whatever
these settings say. The settings are requests that search engines honour, not
access control: only a password keeps a share private from someone who has its
link. A page that is already listed disappears the next time the search engine
visits it.

**Google Analytics** runs only on the home page, and only while **Show the home
page** is on. Share, receive, invite and password reset links, sign-in and the
app itself are never measured, because their addresses would reach Google.
Advertising features are off. Analytics sets cookies and sends the visitor's IP
address to Google; check whether your visitors must be told or asked first.

**Cover image:** the picture link cards show for the site and for shares. Any
picture the browser can open works; it is cropped to 1200 × 630 pixels and
converted before it is uploaded. Without an uploaded cover, the Palmyra cover
is shown, and **Remove cover** brings it back. Chat apps keep a card for a
while, so an old picture can still appear for links sent before the change.

### Email / SMTP

Outgoing email for invites, password resets, link emails and security notices.

| Setting | Default | Notes |
|---|---|---|
| Send email (SMTP) | off | Without it, links can only be copied. |
| Host, port | —, `587` | The mail server. |
| Connection security | STARTTLS | STARTTLS, TLS or none (unencrypted). |
| Username, password | — | The password is write-only and stored sealed by `instance.key`. |
| Sender name, sender address | — | Many servers accept only the account's own address. |
| The server doesn't require authentication | off | For a relay on your network. |
| Allow a self-signed certificate | off | Only for servers you control. |

Use the test button to send a test email before relying on it. The test email
lists the settings it was sent with (server, security, sign-in name, sender);
the password is never part of it.

### Identity providers

Sign-in with OpenID Connect or OAuth2 providers. Client secrets are
write-only. **Password sign-in** can be turned off to make the instance
single sign-on only; this is allowed only while an administrator can sign in
through a tested provider. If every provider later fails,
[`palmyra admin recover`](#restore-administrator-access) turns password
sign-in back on. SSO works only on the public address.

When a provider sends a profile picture, Palmyra downloads it in the
background (at most once a day) and shows it in the account menu. Only
PNG, JPEG and WebP pictures up to 1 MiB from public `https` addresses are
kept.

### Security

Three cards: **Sign-in and sessions**, **Bot protection** and **Public links**.

| Sign-in and sessions | Default | Range |
|---|---|---|
| Account password minimum length | 8 | 8 or more |
| Public link password minimum length | 8 | 8 or more |
| Failed sign-ins before lockout | 5 | 3 or more |
| Lockout duration | 10 minutes | 1 minute or more |
| Idle session timeout | 7 days | 1–30 days |
| Maximum session lifetime | 30 days | 1–90 days |
| Re-authentication window | 5 minutes | 1–15 minutes |
| Password reset link validity | 60 minutes | 5–1440 minutes |
| Default invite validity | 24 hours | 1–720 hours |
| Require two-factor authentication for local accounts | off | |
| Allow trusted devices | on | |
| Trusted device duration | 30 days | 1–365 days |

**Bot protection** shows a box from Cloudflare Turnstile or Google reCAPTCHA v2
on the forms anyone can reach, so scripts cannot use them. It works only on a
public domain: until the [public address](#general) names one, no service can
be chosen.

| Bot protection | Default | Notes |
|---|---|---|
| Service | off | Cloudflare Turnstile or Google reCAPTCHA v2. |
| Site key, secret key | — | From the service's own console. The secret key is write-only and stored sealed by `instance.key`. |
| Sign-in | on | |
| Forgot password | on | |
| Uploads to receive links | on | Asked once, before the first upload of a visit. |
| Share passwords | off | Only shares that have a password. |

To set it up:

1. Create the keys. For Turnstile, add a widget in the Cloudflare dashboard in
   **Managed** mode. For reCAPTCHA, choose the type **v2, "I'm not a robot"
   checkbox**. Enter the host name of your public address there.
2. Choose the service, enter both keys and save.
3. Open Palmyra at its public address and complete the box that appears on the
   card. Only then do the forms ask for
   it, so wrong keys cannot lock you out. New keys need this test again.

Visitors who open Palmyra at a local address are not asked.

The visitor's browser loads the box from Cloudflare or Google, which then see
the visitor's IP address. If the service cannot be reached, the forms that use
it refuse until it answers again; see
[Bot protection keeps you out](#bot-protection-keeps-you-out).

| Public links | Default | Notes |
|---|---|---|
| Maximum link lifetime | no maximum | Links can't be created with a longer expiry. |
| Users may send links by email | on | Needs SMTP. |
| Link emails per hour (whole server) | 500 | 1–100000. Past it, sending waits for the hour to pass. |

Sensitive actions (downloading a backup, changing network settings, managing
providers) ask for the password again once the re-authentication window has
passed.

### Quotas

| Setting | Default | Notes |
|---|---|---|
| Default storage quota per user | unlimited | Zero means no storage at all. A user's own quota overrides it. |
| Maximum file size | unlimited | Zero blocks every upload. |

### Backup

Backups by hand or on a schedule. See [Backups from Settings](#backups-from-settings).

## Users

Administrators manage accounts under **Users**. The **High-impact actions** on a
user's page decide what happens to an account:

- **Deactivate this user** signs the user out everywhere and blocks sign-in.
  Files are kept, also those of expired shares set to delete them. Shares and
  receive links stay closed until the account is reactivated.
- **Sign out of all sessions** ends every session; the user can sign in again.
- **Delete this user** removes the account for good, active or not. It asks
  twice, and the second step lists what goes: files, folders, received files,
  shares, receive links and open invitations.

Deleting cannot be undone. The user's sessions, shares and receive links close
at once, and the username and email address can be used again. The files are
removed in the background, so freeing the space of a large account takes a
while. The [audit log](#audit-log) records who deleted the user and how many
files and links went with the account; its older entries keep the username.

You cannot delete your own account or the only active administrator.

## Shares

Besides its expiry, limits, password and recipients, a share has two options
of its owner's. Both are off on a new share and can be changed later.

- **Email notification:** "Email me when files are downloaded" mails the owner
  when visitors download files from the share: which files and how many
  downloads so far. Downloads within 10 minutes of a mail arrive together in
  the next one. The mail never includes the visitor's IP address, and the
  owner's own downloads from My Files do not count. Needs
  [Email / SMTP](#email--smtp).
- **Delete the files too when it expires:** needs an expiry date. Once the
  share expires, its files and folders are deleted permanently from the
  owner's My Files, within 15 minutes. A file or folder that another share
  still offers (one that has not expired) is kept. The share itself stays in
  the list as expired, with its counts, and the deletion is recorded in the
  [audit log](#audit-log). The download limit never deletes anything.

### Link card

When a share link is pasted into a chat or social app, the app shows a card
for it: the share's name (or the file's name, if it is one file), the number
of files, their size, the expiry date and, when the share shows its owner,
the owner's name, with the [cover image](#seo-and-link-card). The card is in the
instance's default language. A password-protected share shows only that it needs a
password; a paused, expired, used-up or unknown link shows the instance's
usual card, so the card never tells whether a link exists. Showing the card
does not count as a view.

## Audit log

Administrators find it under **Audit log** in the admin menu. It lists who did
what, when and from where, newest first: sign-ins and failed sign-ins, account
and role changes, settings changes, uploads and deletions, shares, receive
links, backups and the [recovery commands](#recovery).

Each row shows the time, the event, the username, what it acted on, the result
(success, failed or denied) and the IP address. Select a row for the details:
the exact time, the user's role, the browser, the request ID, the error code of
a failed event and any extra facts recorded with it.

Filter the list by:

- **Search:** part of a username, an IP address or the name of what was acted on.
- **Event type:** security, users, files, shares, receive links or system.
- **Result:** success, failed or denied.
- **Date range:** whole days, in your browser's time zone.

The filters are part of the page address, so a filtered view can be bookmarked
or shared with another administrator.

Events are kept for the audit retention period (90 days by default) and then
removed by a background job. Passwords, codes, keys and other secrets are never
recorded, so they never appear here.

## Environment variables

Palmyra reads `PALMYRA_*` variables once, at start. It starts with none set.
An empty value counts as unset; enumerated and boolean values are
case-insensitive. Product settings (SMTP, quotas, security, retention) live in
the database and are changed in [Settings](#settings), never in the
environment. Any invalid value stops startup; see
[Startup failures and warnings](#startup-failures-and-warnings).

| Variable | Default | Accepted values |
|---|---|---|
| `PALMYRA_BASE_URL` | `http://localhost:<PALMYRA_PORT>` | the [public address](#the-public-address); wins over the setting |
| `PALMYRA_ALLOWED_IPS` | unset (the setting decides) | up to 32 comma-separated IP addresses/CIDR ranges; see [Allowed IP addresses](#allowed-ip-addresses) |
| `PALMYRA_SETUP_CODE` | unset (a code is printed in the log) | 8–64 letters and digits; see [Setup code](#setup-code) |
| `PALMYRA_TRUST_PROXY` | `auto` | `auto`, `off`, or IP addresses/CIDR ranges; see [Visitor addresses](#visitor-addresses) |
| `PALMYRA_DEFAULT_LANGUAGE` | — | language suggested by the setup wizard only |
| `PALMYRA_HOST` | `0.0.0.0` | an IPv4 or IPv6 address to listen on |
| `PALMYRA_PORT` | `5487` | `1`–`65535` |
| `PALMYRA_DATA_DIR` | `/data` | a directory |
| `PALMYRA_FILES_DIR` | `/files` in the image (`files` inside the data directory otherwise) | an existing directory; see [Files directory](#files-directory) |
| `PALMYRA_STORAGE_PROVIDER` | `local` | `local`, `s3`; see [S3 storage](#s3-storage) |
| `PALMYRA_STORAGE_ORPHAN_REAP` | `false` | `true`, `false` |
| `PALMYRA_LOG_LEVEL` | `info` | a log filter, such as `debug` |
| `PALMYRA_LOG_FORMAT` | `json` | `json`, `pretty` |
| `PALMYRA_DB_READ_CONNECTIONS` | `4` | `1`–`16` |
| `PALMYRA_DB_SYNCHRONOUS` | `full` | `full`, `normal` |
| `PALMYRA_ZIP_MAX_ENTRIES` | `100000` | `1`–`10000000` |
| `PALMYRA_JOB_WORKERS` | `2` | `1`–`64`; see [Background jobs](#background-jobs) |
| `PALMYRA_SHUTDOWN_GRACE_SECS` | `30` | `1`–`3600` |
| `PALMYRA_UPLOAD_BUFFER_BYTES` | `262144` | `4096`–`16777216` |
| `PALMYRA_MAX_CONCURRENT_TRANSFERS` | `3` | `1`–`64`; advisory, used by the web app |

`PALMYRA_UID` and `PALMYRA_GID` do not exist; run the container with Docker's
`user:` instead.

## Storage

### Files directory

With local storage, uploaded files live in the files directory: finished
files in `objects/`, uploads still arriving in `uploads/`. The database,
settings, `instance.key` and backups stay in the data directory. Keep the
whole files directory on one volume, so a finished upload moves into place by
rename instead of being copied.

Palmyra writes a marker, `.palmyra-files`, at the root of the files directory
and checks it at every start. It is derived from `instance.key`, so it names
the installation that owns the files. Startup stops with
`STARTUP_FILES_VOLUME_MISMATCH` when the marker belongs to another
installation, or when it is missing while the database lists stored files
(usually a volume that is not mounted). An empty files directory is marked
only while the database lists no files.

With S3 storage no files directory is used.

### S3 storage

Set `PALMYRA_STORAGE_PROVIDER=s3` and:

| Variable | Default | Accepted values |
|---|---|---|
| `PALMYRA_S3_ENDPOINT` | **required** | `http`/`https` URL, host and port only |
| `PALMYRA_S3_REGION` | **required** | region name |
| `PALMYRA_S3_BUCKET` | **required** | an existing bucket |
| `PALMYRA_S3_ACCESS_KEY` | **required** | secret; never logged |
| `PALMYRA_S3_SECRET_KEY` | **required** | secret; never logged |
| `PALMYRA_S3_PUBLIC_ENDPOINT` | `PALMYRA_S3_ENDPOINT` | the URL browsers use, host and port only |
| `PALMYRA_S3_PROFILE` | `generic` | `generic`, `aws`, `minio`, `r2`, `rustfs`, `b2`, `gcs`, `wasabi`, `garage` |
| `PALMYRA_S3_FORCE_PATH_STYLE` | `true` | `true`, `false` |
| `PALMYRA_S3_CA_FILE` | — | a PEM bundle trusted by the S3 client only |
| `PALMYRA_S3_REJECT_UNAUTHORIZED` | `true` | `true`, `false` |
| `PALMYRA_S3_MULTIPART_TTL_HOURS` | `24` | `1`–`720` |
| `PALMYRA_S3_REQUIRE_PART_CHECKSUMS` | profile default | `true`, `false` |

- The profile is never guessed from the endpoint: set `PALMYRA_S3_PROFILE`.
- `PALMYRA_S3_MULTIPART_TTL_HOURS` is how long an unfinished upload may go
  without part activity before Palmyra aborts it and releases its quota. Every
  part request restarts the clock. Every six hours, and once per start,
  Palmyra also aborts incomplete uploads it has no record of that are older
  than 24 hours, where the provider can list them. A bucket lifecycle rule
  `AbortIncompleteMultipartUpload` with `DaysAfterInitiation: 7` is a good
  extra safeguard.
- A provider that requires a checksum on every part cannot take uploads
  straight from the browser. Palmyra then carries the parts itself (browser →
  Palmyra → S3): slower, and limited to files of 77.3 GiB. It logs one warning
  (`data_plane=proxied`) and `/health/ready` reports `"dataPlane": "proxied"`.
  `PALMYRA_S3_REQUIRE_PART_CHECKSUMS=true` turns this on for any profile,
  `false` forces direct uploads; unset, the profile decides (`r2` requires
  checksums) and a startup self-test can switch `r2` back to direct uploads.
- Uploads are never cut off for taking long. A part that sends no data for 60
  seconds is refused and the browser retries it.

## Backup and restore

### A complete backup is three things

Back up all three together; none is useful alone.

1. **The database**: a backup ZIP from Settings, or a file from
   `palmyra db backup`.
2. **`instance.key`** (`/data/instance.key`). It seals the TOTP secrets, the
   SMTP password and identity-provider secrets. A database restored without it
   keeps users and files, but SMTP and external sign-in stop working until
   their secrets are entered again, and everyone must set up two-factor again.
3. **The files**: the files directory, whole, including its `.palmyra-files`
   marker (or the S3 bucket). `uploads/` holds unfinished uploads and need not
   be backed up.

### Backups from Settings

**Settings → Backup**:

- **Back up now** writes one ZIP with a consistent copy of the database and
  `instance.key`, while the server keeps serving.
- **Automatic backups** take the same ZIP every day, week or month. Only the
  newest automatic backups are kept, up to the count you set (1–100); backups
  taken by hand are never deleted by the schedule.
- Backups are stored in `/data/backups/` as
  `palmyra-backup-<UTC time>-auto.zip` or `-manual.zip`.
- Downloading or deleting a backup asks for the password again. All of it is
  audited.

These backups do **not** include the files, and they sit on the same disk as
the data. Copy them elsewhere together with a copy of the files directory. A
backup holds `instance.key`: keep it as safe as a password.

### Backups from the command line

```sh
docker exec palmyra palmyra db backup --out /data --allow-concurrent
```

Writes one consistent file such as `/data/palmyra-20260922T031500Z.db` while
the server runs. The output directory must already exist (the image has no
shell to create one), so use `/data` or a folder you mounted; an existing file
is never overwritten. Without `--allow-concurrent` the command refuses to run
while a server uses the data directory.

**Never copy a live `palmyra.db`.** Recent changes live in `palmyra.db-wal`
until they are checkpointed, so a copied `palmyra.db` is torn. Use a backup.

Other commands:

- `palmyra db check` runs SQLite's integrity check; prints `ok` and exits `0`
  when intact.
- `palmyra migrate` applies the database migrations and exits. The server does
  this itself at start; use it only to migrate at a chosen moment.

### Restore

1. Stop Palmyra.
2. Restore the files directory (or the S3 bucket).
3. Put `instance.key` in the data directory, mode `0600`, owned by UID 10001.
4. Copy the database backup to `palmyra.db` in the data directory (from a
   Settings backup, unzip it: it holds `palmyra.db` and `instance.key`), and
   delete any `palmyra.db-wal` and `palmyra.db-shm` there.
5. Optionally run `palmyra db check`.
6. Start Palmyra.

Restore all three from the same backup: a database newer than the files
points at missing files, and a database that lists files does not start next
to a files directory without its marker.

### Exit codes of the database commands

| Code | Meaning |
|---|---|
| `0` | success |
| `1` | the command failed while running |
| `65` | the integrity check found problems |
| `66` | there is no database in the data directory |
| `73` | the backup destination is not usable, or the file already exists |
| `78` | a running server uses the data directory, or the configuration, data directory or database cannot be used |

Every failure prints one line to standard error starting with `FATAL:` and a
stable code, such as `STARTUP_DATA_DIR_IN_USE`. Secrets are never printed.

## Recovery

These commands work when the web interface cannot. They run against the data
directory, need no sign-in, and change the database, so the server must be
stopped first. Every run is recorded in the audit log as `operator_cli`.

The image has no shell, so `docker exec` cannot run them on a stopped server;
run a one-off container with the same volumes and environment instead:

```sh
# Docker Compose
docker compose stop palmyra
docker compose run --rm palmyra <command>
docker compose start palmyra

# docker run
docker stop palmyra
docker run --rm -v palmyra-data:/data -v palmyra-files:/files --env-file palmyra.env \
  ghcr.io/buadamlaz/palmyra:latest <command>
docker start palmyra
```

### Bot protection keeps you out

- Open Palmyra on its local address. The forms do not ask for the check
  there.
- Or stop the server and run `palmyra admin disable-captcha`. It switches the
  check off on every form and keeps the keys.

### Network settings lock you out

A wrong public address, an allowed IP list without your address, or a removed
local name can leave your browser with `421`. Ways back in:

- Open Palmyra at its public address, or at `http://localhost:<port>` on the
  server itself, and fix the setting.
- In the container environment (works from panels like CasaOS too), set the
  variable and restart:

  | Problem | Variable |
  |---|---|
  | The public address is wrong | `PALMYRA_BASE_URL=https://files.example.com` |
  | Your IP address is not allowed | `PALMYRA_ALLOWED_IPS=0.0.0.0/0,::/0` |

  While a variable is set it wins and the setting is locked. Once the setting
  is right, remove the variable and restart.
- Run `palmyra admin reset-network`. It clears the public address, the allowed
  IP addresses (every address works again) and the extra local names. Variables
  that are set still win; the output says so. With every value already at its
  default nothing is changed. The old name `reset-public-url` still works.

  ```text
  Network settings reset: public URL cleared (was https://old.example.com); allowed IP addresses cleared, every address works again (192.168.1.0/24). Links use http://localhost:5487 until a public URL is set. Start the server again (for example `docker compose start palmyra`), open it on its local address and set the public URL in Settings > General.
  ```

### Restore administrator access

```sh
palmyra admin recover <user>
```

`<user>` is a user id, email address or username (in that order,
case-insensitive; an email match wins). The account must exist. It becomes an
active administrator: promoted if needed, reactivated, its lockout cleared,
and password sign-in turned back on for the instance if it was off. When the
account is promoted, all its sessions are signed out. Safe to repeat.

### Reset a password

```sh
palmyra user reset-password <id>
```

`<id>` is the user id from the user list. The account gets a new random
temporary password, printed once; must choose a new one at the next sign-in;
loses all sessions and trusted devices; and its lockout is cleared. Palmyra
stores only the hash and cannot show the password again: if it is lost, run
the command again.

### Exit codes of the recovery commands

| Code | Meaning |
|---|---|
| `0` | done |
| `1` | failed and rolled back; nothing changed |
| `2` | invalid command line, for example a malformed user id |
| `67` | no account matches; nothing changed |
| `74` | the password was reset but could not be printed; run the command again |
| `78` | a running server uses the data directory; stop it first |

## Background jobs

`PALMYRA_JOB_WORKERS` sets how many background jobs run at once. Jobs are
stored in the database, so queued work survives restarts and backups.

- A failed job is retried after 30 seconds, doubling up to 6 hours. A job out
  of attempts is marked `dead` and logged as `job.dead_lettered`.
- On shutdown, running jobs get `PALMYRA_SHUTDOWN_GRACE_SECS` to finish; an
  unfinished job runs again after the next start.
- Abandoned uploads clean themselves up: an upload with no data for 24 hours
  expires, and its reserved quota and staging files are released. Completed
  files are never touched.
- Every 15 minutes, expired shares set to delete their files on expiry have
  their files deleted (see [Shares](#shares)). What [deleted users](#users)
  stored is removed right after the deletion; anything left is picked up here.

## Startup failures and warnings

An invalid variable stops startup with `STARTUP_CONFIG_INVALID`, listing every
offending variable with the value received (secrets as `(value withheld)`) and
the rule it broke. These start normally but warn:

| Condition | Warning |
|---|---|
| `PALMYRA_BASE_URL` unset | `STARTUP_BASE_URL_DEFAULTED`: links point at `http://localhost:<port>` |
| setup not done yet | the setup code (see [Setup code](#setup-code)) |
| first plain-http use of a public IP | see [Plain http and the warning in the log](#plain-http-and-the-warning-in-the-log) |
| `PALMYRA_S3_REJECT_UNAUTHORIZED=false` | TLS checks are off for S3; prefer `PALMYRA_S3_CA_FILE` |
| `PALMYRA_S3_*` set with local storage | the S3 variables are ignored |
| `uploads/` and `objects/` on different filesystems | `STARTUP_UPLOADS_STORAGE_CROSS_DEVICE`: each upload is copied instead of renamed |
| an unknown `PALMYRA_*` variable | ignored; check it for typos |

## FAQ

**Where is the setup code?**
In the server log: `docker logs palmyra`, or your panel's log view. It changes
on every restart until setup is done. See [Setup code](#setup-code).

**I opened Palmyra over Tailscale (or another IP) and got 421.**
That IP is not in the allowed IP addresses. Add it, or its network, such as
`100.100.53.0/24`. See [Allowed IP addresses](#allowed-ip-addresses).

**I set the allowed IP addresses but can still open Palmyra at an address not
in the list.**
You are on the public address, which always opens, or on `localhost`. See
[What the list checks](#what-the-list-checks).

**Can I let only my own computer in?**
No: the allowed IP addresses name the server's addresses, not the visitors'.
Use your router, firewall or Tailscale ACLs.

**Uploads through Cloudflare Tunnel are slow.**
The tunnel sets the speed. At home, open Palmyra at its local address
(`http://192.168.1.18:5487`) or over Tailscale for full network speed. Shared
links keep using the public address.

**Palmyra won't start: `STARTUP_FILES_VOLUME_MISMATCH`.**
`/files` is missing, empty while the database lists files, or belongs to
another installation. Mount the right files volume. See
[Files directory](#files-directory).

**I locked myself out after changing network settings.**
See [Network settings lock you out](#network-settings-lock-you-out).

**I lost the administrator password.**
`palmyra admin recover <user>` and `palmyra user reset-password <id>`. See
[Recovery](#recovery).

**Emails are not sent.**
Turn on **Send email (SMTP)** in Settings and send a test email. See
[Email / SMTP](#email--smtp).

**What do I need to back up?**
The database backup, `instance.key` and the files, together. See
[Backup and restore](#backup-and-restore).
