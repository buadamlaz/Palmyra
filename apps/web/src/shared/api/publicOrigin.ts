import { resolveBasename } from "./basePath";

// The public address an administrator configured (bootstrap `publicUrl`),
// recorded by the app whenever the bootstrap document loads. Links handed to
// other people are built from it, so a link copied while browsing on the
// local network still opens from outside.
let configured: string | null = null;

function trimOrigin(value: string): string {
  return value.trim().replace(/\/+$/, "");
}

/** Records the configured public address; `null` or blank means none. */
export function setPublicUrl(url: string | null): void {
  const trimmed = url === null ? "" : trimOrigin(url);
  configured = trimmed === "" ? null : trimmed;
}

/** The configured public address, or `null` when only this page's origin is known. */
export function configuredPublicUrl(): string | null {
  return configured;
}

/** Test hook: forgets the configured public address. */
export function resetPublicUrl(): void {
  configured = null;
}

export interface PublicLinkOptions {
  publicUrl?: string | null;
  origin?: string;
  baseURI?: string;
}

/**
 * The absolute address of an app path meant for someone else (a share, a
 * receive link): the configured public address when one is set, otherwise
 * this page's origin under the app's base path.
 */
export function publicAppUrl(
  path: string,
  {
    publicUrl = configured,
    origin = window.location.origin,
    baseURI = document.baseURI,
  }: PublicLinkOptions = {},
): string {
  const suffix = path.startsWith("/") ? path : `/${path}`;
  if (publicUrl !== null) {
    return `${trimOrigin(publicUrl)}${suffix}`;
  }
  const base = resolveBasename(baseURI);
  return `${origin}${base === "/" ? "" : base}${suffix}`;
}

/**
 * The absolute address of an app path for the person using this page (the
 * owner opening their own upload page): this page's origin under the app's
 * base path, whatever public address is configured. Someone browsing on the
 * local network stays there, so the page opens without the internet and its
 * uploads never go through the tunnel.
 */
export function localAppUrl(
  path: string,
  { origin, baseURI }: Omit<PublicLinkOptions, "publicUrl"> = {},
): string {
  return publicAppUrl(path, {
    publicUrl: null,
    ...(origin === undefined ? {} : { origin }),
    ...(baseURI === undefined ? {} : { baseURI }),
  });
}

/** `localhost` or a loopback IP literal, which always reaches the instance. */
export function isLoopbackHost(hostname: string): boolean {
  return (
    hostname === "localhost" ||
    hostname.endsWith(".localhost") ||
    hostname === "[::1]" ||
    /^127(?:\.\d{1,3}){3}$/.test(hostname)
  );
}

const LOCAL_NAME_SUFFIXES = [".local", ".lan", ".home.arpa", ".internal", ".localdomain"];

function ipv4Parts(hostname: string): number[] | null {
  if (!/^\d{1,3}(?:\.\d{1,3}){3}$/.test(hostname)) {
    return null;
  }
  const parts = hostname.split(".").map(Number);
  return parts.every((part) => part <= 255) ? parts : null;
}

/** A private, link-local or loopback IP literal (as `URL.hostname` spells it). */
export function isPrivateIpHost(hostname: string): boolean {
  const v4 = ipv4Parts(hostname);
  if (v4 !== null) {
    const [a = 0, b = 0] = v4;
    return (
      a === 10 ||
      a === 127 ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 169 && b === 254)
    );
  }
  if (hostname.startsWith("[") && hostname.endsWith("]")) {
    const inner = hostname.slice(1, -1).toLowerCase();
    return (
      inner === "::1" || /^f[cd][0-9a-f]{0,2}:/.test(inner) || /^fe[89ab][0-9a-f]?:/.test(inner)
    );
  }
  return false;
}

/**
 * A host the public address may name with plain http, mirroring the server:
 * loopback, a private IP literal, a single-label name or a local-only suffix.
 */
export function isLocalHttpHost(hostname: string): boolean {
  if (isLoopbackHost(hostname) || isPrivateIpHost(hostname)) {
    return true;
  }
  if (ipv4Parts(hostname) !== null || hostname.startsWith("[")) {
    return false;
  }
  return (
    !hostname.includes(".") ||
    LOCAL_NAME_SUFFIXES.some(
      (suffix) => hostname.endsWith(suffix) && hostname.length > suffix.length,
    )
  );
}

/** A typed public address without the spaces and trailing slashes people often paste. */
export function normalizeOriginInput(value: string): string {
  return trimOrigin(value);
}

/**
 * Whether a typed value is an origin the server can accept as the public
 * address: `https://host[:port]` with nothing after it, or `http` for a
 * local host. The server validates again; this only catches typos early.
 */
export function isPublicOriginInput(value: string): boolean {
  const candidate = trimOrigin(value);
  if (/[?#\s]/.test(candidate)) {
    return false;
  }
  let url: URL;
  try {
    url = new URL(candidate);
  } catch {
    return false;
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") {
    return false;
  }
  if (url.username !== "" || url.password !== "" || url.pathname !== "/" || url.hostname === "") {
    return false;
  }
  if (url.port === "0") {
    return false;
  }
  return url.protocol === "https:" || isLocalHttpHost(url.hostname);
}

/**
 * The address this page was opened with, offered as the public address
 * during setup: whatever the owner typed in the address bar, when the server
 * would accept it. An http address on the internet is not offered.
 */
export function suggestedPublicUrl(origin: string = window.location.origin): string {
  return isPublicOriginInput(origin) ? normalizeOriginInput(origin) : "";
}
