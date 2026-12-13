import { afterEach, describe, expect, test } from "vitest";
import { readSiderCollapsed, SIDER_COOKIE, writeSiderCollapsed } from "./siderPreference";

afterEach(() => {
  document.cookie = `${SIDER_COOKIE}=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/`;
});

describe("sider preference", () => {
  test("is expanded until the user collapses it", () => {
    expect(readSiderCollapsed()).toBe(false);
  });

  test("a collapsed sidebar is remembered in a cookie", () => {
    writeSiderCollapsed(true);
    expect(readSiderCollapsed()).toBe(true);
    writeSiderCollapsed(false);
    expect(readSiderCollapsed()).toBe(false);
  });
});
