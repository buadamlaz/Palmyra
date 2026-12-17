# 🌴 Palmyra - Open-Source File Transfer

<p align="center">
  <img src="docs/assets/readme/banner.png" alt="Palmyra Banner" style="width: 100%;"/>
</p>

**Palmyra** is a **fast**, **secure** and **open-source** alternative to file transfer services like **WeTransfer**, **SendGB**, **Send Anywhere** and **Files.fm**, that you run on your own server.

> **Palmyra continues [Palmr.](https://github.com/kyantech/Palmr)**, the open-source file transfer project created by **[Daniel Luiz Alves](https://github.com/danielalves96)** and **[Kyantech](https://github.com/kyantech)**. Palmr was archived in 2026; Palmyra picks it up from Palmr's unreleased v4 rewrite (Rust + React) and keeps the look and spirit of Palmr v3. Thank you, Daniel, for building it and for sharing it with everyone. 💚

<div align="center">

[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-2b9727)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.6.1-2b9727)](https://github.com/buadamlaz/Palmyra/releases)
[![Built with Rust](https://img.shields.io/badge/server-Rust-2b9727)](apps/server)
[![React](https://img.shields.io/badge/web-React%2019-2b9727)](apps/web)

</div>

🔗 **Documentation:** [docs/GUIDE.md](docs/GUIDE.md): install, setup, network access, settings, backups, recovery and FAQ

## 📌 Why Choose Palmyra?

- **Self-hosted** – Deploy on your own server, NAS or VPS with a single container.
- **Full control** – No third-party services, no tracking, no telemetry. Your files never leave your server.
- **No artificial limits** – Share files of any size without hidden restrictions or fees. Set quotas only if you want them.
- **Folder organization** – Create folders, move files, rename and describe them in place.
- **Share and receive** – Send expiring, password-protected links, or let anyone upload to you through a receive link.
- **Simple deployment** – One binary, one port, a data volume and a files volume. SQLite and local disk work with zero configuration.
- **Scalable storage** – Optional S3-compatible object storage (AWS, Cloudflare R2, MinIO, Backblaze B2, Wasabi, Garage and more).
- **Light and dark themes** – Every screen follows your system theme, or the one you pick, in 23 languages.
- **Secure by default** – Memory-safe server, two-factor authentication, single sign-on, CSRF protection, rate limiting, an audit log and security notices by email.

## ✨ What's New Compared to Palmr v3

Palmyra is a full rewrite. Highlights:

| | Palmr v3 | Palmyra |
|---|---|---|
| **Server** | Node.js (Fastify) | **Rust** (Axum + Tokio), one memory-safe binary |
| **Large uploads** | Single request | **Resumable, chunked uploads** (TUS 1.0 and S3 multipart). Pause, resume, survive a dropped connection |
| **Downloads** | Single files | Single files, or **folders and selections as one ZIP** (streamed, ZIP64) |
| **Behind a proxy** | Manual setup | **Built-in public address** with Cloudflare Tunnel, Caddy and nginx support; trusted-proxy detection |
| **Local network** | Same URL everywhere | **Local access next to the public address**: upload on your LAN at full speed while recipients download from your public domain |
| **Sign-in** | Password, OIDC | Password, **TOTP two-factor**, backup codes, trusted devices, **OpenID Connect / OAuth 2.0** providers |
| **Receive links** | Standard page | Standard page and a **full-screen "hero" layout**, file-type and size limits, required name or email |
| **Languages** | Several | **23 languages**, right-to-left included |
| **Container** | Node image, about 1.2 GB | **Distroless, non-root image, about 10× smaller**, no shell, built-in health check, amd64 and arm64 |
| **File preview** | In the browser | Removed on purpose: files are **downloaded, never rendered** by the server |

## 🚀 Technologies Used

### **Palmyra** is built with a focus on **performance**, **security** and **stability**.

<div align="center">
  <img src="docs/assets/readme/stack.png" style="width: 100%; border-radius: 15px;" />
</div>

### **Backend & API**
- **Rust (Axum + Tokio)** – Asynchronous, memory-safe HTTP server. `unsafe` code is forbidden.
- **SQLite** – Zero-configuration database in WAL mode, with integrity checks and online backups.
- **Local disk or S3** – Files on the local filesystem, or in any S3-compatible object storage.
- **OpenAPI** – Every endpoint is documented; an interactive reference is built in.

### **Frontend**
- **React 19 + TypeScript + Ant Design 6** – Modern, fast web interface with light and dark themes.
- **Embedded** – The web app is compiled into the server binary. Nothing else to deploy.

## 🛠️ How It Works

1. **Web Interface** → Built with React and TypeScript, embedded in the server and served from the same port.
2. **Backend API** → Rust (Axum) handles requests, authentication and file operations.
3. **Uploads** → Files go up in parts over the TUS protocol (or S3 multipart) and resume after an interruption.
4. **Database** → SQLite stores users, folders, shares and settings with zero configuration.
5. **Storage** → Files live on local disk or in S3-compatible object storage.

## 🐳 Run with Docker

### Quick start

```bash
docker run -d \
  --name palmyra \
  --restart unless-stopped \
  -p 5487:5487 \
  -v palmyra-data:/data \
  -v palmyra-files:/files \
  ghcr.io/buadamlaz/palmyra:latest
```

Open **http://localhost:5487** and the setup wizard creates the first administrator account. It asks for the **setup code** printed in the server log (`docker logs palmyra`), so nobody else can claim a server that is already reachable.

Images are published to GitHub Container Registry for **amd64 and arm64** (servers, NAS boxes, Raspberry Pi 4/5 and Apple Silicon). Pick a tag:

| Tag | Follows |
|---|---|
| `latest` | The newest stable release |
| `0.6` | The newest 0.6.x release (bug fixes only) |
| `0.6.1` | Exactly this release |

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
      # Optional: language suggested by the setup wizard.
      PALMYRA_DEFAULT_LANGUAGE: en-US
    volumes:
      # Database, settings and the instance key. Best on a fast disk.
      - palmyra-data:/data
      # Uploaded files. Can be a folder on another, larger disk,
      # for example /mnt/disk2/palmyra:/files
      - palmyra-files:/files

volumes:
  palmyra-data:
  palmyra-files:
```

```bash
docker compose up -d
```

The image is **distroless and runs as a non-root user** (UID 10001) with no shell. It has a **built-in health check**, so `docker ps` shows `healthy` once Palmyra is ready. Palmyra keeps two volumes: `/data` holds the database, settings and instance key, and `/files` holds the uploaded files, so the files can live on another disk. Back up both volumes together. A host folder mounted at `/files` must be writable by UID 10001 (`chown -R 10001:10001 /mnt/disk2/palmyra`). If `/files` is not mounted, or belongs to another installation, Palmyra refuses to start instead of running without your files.

### Verify the image

Release images are **signed with [cosign](https://docs.sigstore.dev/)** (keyless, by this repository's GitHub Actions workflow) and carry build provenance and an SBOM. The Palmyra binary also embeds its dependency list, so scanners such as Trivy or Grype can check the Rust crates inside the distroless image.

```bash
cosign verify ghcr.io/buadamlaz/palmyra:0.6.1 \
  --certificate-identity-regexp '^https://github\.com/buadamlaz/Palmyra/\.github/workflows/publish-image\.yml@refs/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

### Build the image yourself

```bash
git clone https://github.com/buadamlaz/Palmyra.git
cd Palmyra
docker build -t palmyra .
docker run -d --name palmyra -p 5487:5487 -v palmyra-data:/data -v palmyra-files:/files palmyra
```

### Common settings

| Variable | Default | What it does |
|---|---|---|
| `PALMYRA_BASE_URL` | `http://localhost:5487` | The public address. Links in shares, emails and SSO use it. Can also be set in **Settings → General → Public address** |
| `PALMYRA_PORT` | `5487` | Port inside the container |
| `PALMYRA_TRUST_PROXY` | `auto` | Which proxies may report the visitor's address: `auto`, `off`, or a list of IPs/CIDRs |
| `PALMYRA_ALLOWED_IPS` | — | IP addresses and CIDR ranges Palmyra may be opened at, such as `192.168.1.0/24,100.100.53.0/24`. Can also be set in **Settings → General**; empty allows every address |
| `PALMYRA_SETUP_CODE` | generated | Your own setup code, instead of the one printed in the log |
| `PALMYRA_STORAGE_PROVIDER` | `local` | `local` or `s3` (see [S3 storage](docs/GUIDE.md#s3-storage)) |
| `PALMYRA_DEFAULT_LANGUAGE` | — | Language suggested by the setup wizard |
| `PALMYRA_LOG_LEVEL` | `info` | Log detail |

Every option is listed in the [guide](docs/GUIDE.md#environment-variables).

## 🌐 Public Address, Proxies and Local Access

Palmyra knows two kinds of address and treats them differently:

- **The public address** (for example `https://files.example.com`). Every link Palmyra builds, in shares, receive links, emails, invites, password resets and SSO redirects, points here.
- **Local addresses**: `localhost`, IP addresses such as `http://192.168.1.50:5487` or a Tailscale address, and extra local names you add. You can work on your LAN or tailnet at full speed while the people you share with download from the public address. **Allowed IP addresses** (`PALMYRA_ALLOWED_IPS`) limits which IP addresses work; empty allows every address ([examples](docs/GUIDE.md#allowed-ip-addresses)).

Requests for any other host are refused (`421 Misdirected Request`), which blocks DNS-rebinding attacks.

**Cloudflare Tunnel** works out of the box:

```yaml
ingress:
  - hostname: files.example.com
    service: http://palmyra:5487
  - service: http_status:404
```

**Caddy** needs one line:

```caddyfile
files.example.com {
    reverse_proxy palmyra:5487
}
```

**nginx** must keep the `Host` header and must not buffer uploads:

```nginx
location / {
    proxy_pass http://palmyra:5487;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    client_max_body_size 0;
    proxy_request_buffering off;
}
```

Details, visitor addresses and a lock-out recovery guide: [docs/GUIDE.md](docs/GUIDE.md#addresses-and-network-access).

## 📦 Resumable, Chunked Uploads

Large files are uploaded **in parts** over the open [TUS 1.0](https://tus.io) protocol, or straight to your bucket with **S3 multipart**:

- An interrupted upload **resumes where it stopped**, after a dropped connection, a closed laptop or a browser restart.
- Every upload can be **paused, resumed or canceled**, one by one or all at once.
- Uploads keep running **in the background** while you keep working.
- No temporary copies on the server: parts are written as they arrive.

<div align="center">
  <img src="docs/assets/readme/upload-progress.png" alt="Resumable upload in progress" style="width: 100%; border-radius: 8px;" />
</div>

## 🌗 Light and Dark Themes

Every screen, including the public share and receive pages, comes in a light and a dark theme. Palmyra follows the visitor's system setting, and every user can pick their own in the profile menu.

<table>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/dashboard.png" alt="Dashboard (dark)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Dashboard · Dark</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/dashboard-light.png" alt="Dashboard (light)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Dashboard · Light</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/files-list-light.png" alt="My Files (light)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>My Files · Light</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/receive-hero-light.png" alt="Receive Files (light)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Receive Files · Light</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/login-light.png" alt="Login Page (light)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Login Page · Light</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/login.png" alt="Login Page (dark)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Login Page · Dark</strong>
    </td>
  </tr>
</table>

## 📸 Screenshots

<table>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/login.png" alt="Login Page" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Login Page</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/dashboard.png" alt="Dashboard" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Dashboard</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/files-list.png" alt="Files List View" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Files List View</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/files-grid.png" alt="Files Card View" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Files Card View</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/shares.png" alt="Shares Management" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Shares Management</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/share-page.png" alt="Public Share Page" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Public Share Page</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/receive-links.png" alt="Receive Links" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Receive Links</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/receive-page.png" alt="Receive Files" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Receive Files</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/receive-hero.png" alt="Receive Files (Hero Layout)" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Receive Files (Hero Layout)</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/upload-progress.png" alt="Resumable Uploads" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Resumable Uploads</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/settings.png" alt="Settings Panel" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Settings Panel</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/network.png" alt="Public address and allowed IP addresses" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Public Address and Allowed IP Addresses</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/users.png" alt="User Management" style="width: 100%; border-radius: 8px;" />
      <br /><strong>User Management</strong>
    </td>
    <td align="center">
      <img src="docs/assets/readme/profile.png" alt="Profile Page" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Profile Page</strong>
    </td>
  </tr>
  <tr>
    <td align="center">
      <img src="docs/assets/readme/forgot-password.png" alt="Forgot Password" style="width: 100%; border-radius: 8px;" />
      <br /><strong>Forgot Password</strong>
    </td>
  </tr>
</table>

## 🔄 Coming from Palmr v3

Palmyra is a separate, clean install. It does not read Palmr v3 databases, users, files, shares or settings. You can run both side by side.

## 🛠️ Build from Source

Requirements: Rust (the version pinned in `rust-toolchain.toml`), Node.js 24 and pnpm.

```bash
pnpm install --frozen-lockfile
pnpm build:release              # builds the web app, then the server
./target/release/palmyra
```

The server embeds the web app at compile time, so build the web app first. Development notes and the quality gates are in [docs/development](docs/development).

## 🔒 Security

Please report vulnerabilities privately through [GitHub security advisories](https://github.com/buadamlaz/Palmyra/security/advisories/new), not through public issues. Supported versions and response times are in [SECURITY.md](SECURITY.md); release history is in [CHANGELOG.md](CHANGELOG.md).

## 👨‍💻 Maintainer and Original Author

| [**buadamlaz**](https://github.com/buadamlaz) | [**Daniel Luiz Alves**](https://github.com/danielalves96) |
|:---:|:---:|
| <img src="https://github.com/buadamlaz.png" width="150px" alt="buadamlaz" /> | <img src="https://github.com/danielalves96.png" width="150px" alt="Daniel Luiz Alves" /> |
| Palmyra maintainer | Creator of Palmr. (original author) |

## 🙏 Acknowledgements

Palmyra exists because of **[Palmr.](https://github.com/kyantech/Palmr)**, created by **Daniel Luiz Alves** and **Kyantech**. The server, the web interface and most of the tests come from Palmr's v4 rewrite, and the design follows Palmr v3. Thanks also to everyone who contributed to Palmr and supported it.

"Palmr" is the name of the original project and is used here only to credit its origin. Palmyra is not affiliated with or endorsed by the Palmr authors or Kyantech. See [NOTICE](NOTICE).

## ⭐ Star History

  <a href="https://www.star-history.com/#buadamlaz/Palmyra&Date">
   <picture>
     <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=buadamlaz/Palmyra&type=Date&theme=dark" />
     <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=buadamlaz/Palmyra&type=Date" />
     <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=buadamlaz/Palmyra&type=Date" />
   </picture>
  </a>

## 📄 License

[GNU Affero General Public License v3.0 only](LICENSE) (AGPL-3.0-only). If you run a modified version of Palmyra as a network service, you must offer its source code to the users of that service.
