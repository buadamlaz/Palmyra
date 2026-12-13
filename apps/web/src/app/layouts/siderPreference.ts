import { readCookie } from "../../shared/api/csrf";

/** Remembers a collapsed sidebar across pages and reloads; not sensitive. */
export const SIDER_COOKIE = "palmyra_sider";
const ONE_YEAR_SECONDS = 365 * 24 * 60 * 60;

export function readSiderCollapsed(cookies: string = document.cookie): boolean {
  return readCookie(SIDER_COOKIE, cookies) === "collapsed";
}

export function writeSiderCollapsed(collapsed: boolean): void {
  const secure = window.location.protocol === "https:" ? "; Secure" : "";
  document.cookie = `${SIDER_COOKIE}=${collapsed ? "collapsed" : "expanded"}; path=/; max-age=${String(ONE_YEAR_SECONDS)}; SameSite=Lax${secure}`;
}
