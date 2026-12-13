export const CSRF_COOKIE = "palmyra_csrf";
/** On https the server names it `__Host-palmyra_csrf` (no sibling subdomain can set that). */
export const HOST_CSRF_COOKIE = "__Host-palmyra_csrf";
export const CSRF_HEADER = "X-Palmyra-CSRF";

export function readCookie(name: string, cookies: string = document.cookie): string | null {
  for (const pair of cookies.split(";")) {
    const separator = pair.indexOf("=");
    if (separator !== -1 && pair.slice(0, separator).trim() === name) {
      return pair.slice(separator + 1).trim();
    }
  }
  return null;
}

/** The CSRF token to echo: the host-bound cookie on https, else the plain one. */
export function readCsrfToken(cookies: string = document.cookie): string | null {
  return readCookie(HOST_CSRF_COOKIE, cookies) ?? readCookie(CSRF_COOKIE, cookies);
}
