# Running behind a reverse proxy or a tunnel

Palmyra answers on two kinds of address:

- **The public address** you set in *Settings → General → Public address* (or
  with `PALMYRA_BASE_URL`), for example `https://files.example.com`. Every link
  Palmyra builds (shares, receive links, emails, invites, password resets, SSO
  redirects) uses it.
- **Local addresses**: `localhost`, private IP addresses such as
  `http://192.168.1.10:5487` (while *Local network access* is on), and the
  extra local names you list.

Palmyra tells them apart by the `Host` header the browser sent. A request for
any other host is refused with **421 Misdirected Request**. This stops DNS
rebinding: someone pointing their own domain at your server gets nothing.

So the one rule for a proxy is: **pass the browser's `Host` on unchanged.**
If your proxy cannot, Palmyra also accepts the original host from
`X-Forwarded-Host`, but only from a proxy it trusts (see below) and only when
that value is exactly your public host.

## Cloudflare Tunnel

`cloudflared` keeps the `Host` header by default. Point the public hostname at
Palmyra's local address, for example:

```yaml
ingress:
  - hostname: files.example.com
    service: http://palmyra:5487
  - service: http_status:404
```

Do not set `httpHostHeader` to anything but your public host.

## Caddy

Caddy keeps `Host` by default:

```caddyfile
files.example.com {
    reverse_proxy palmyra:5487
}
```

## nginx

nginx replaces `Host` with the upstream address unless you say otherwise:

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

## Visitor addresses

Sign-in protection and rate limits count per visitor address. With the default
`PALMYRA_TRUST_PROXY=auto` Palmyra reads the visitor's address from
`CF-Connecting-IP` / `X-Forwarded-For` when the connection comes from
Cloudflare's published ranges, or from a private address (your tunnel or proxy)
asking for the public host. Requests on a local address always count as the
device that sent them.

For the strictest setup give your proxy a fixed address and name it:
`PALMYRA_TRUST_PROXY=172.20.0.10`. See
[configuration.md](configuration.md#visitor-addresses-behind-a-proxy).

## When you see 421

The log says, at most once a minute:

```
request refused with 421: the Host is neither the public address nor a local one
```

with the host it received. Usually one of:

- The proxy does not pass `Host` on (nginx without `proxy_set_header Host $host`).
- The public address in the settings does not match the domain you open
  (a typo, `www.` missing, a different port).
- *Local network access* is off and you opened a private IP address.

If you locked yourself out, set `PALMYRA_BASE_URL` (the right address) or
`PALMYRA_LAN_ACCESS=on` in the container environment and restart, or stop the
container and run `palmyra admin reset-network` (see
[recovery.md](recovery.md#network-settings-lock-you-out)).