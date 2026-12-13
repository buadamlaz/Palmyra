import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { http, HttpResponse } from "msw";
import type { RouteObject } from "react-router";
import { afterEach, expect, test, vi } from "vitest";
import { bootHandlers, bootstrapFixture, meFixture } from "../../test/bootFixtures";
import { renderRouter } from "../../test/renderRouter";
import { renderSession, resetSessionHarness } from "../../test/renderSession";
import { server } from "../../test/server";
import type { BootState } from "../bootstrap/bootState";
import { authenticatedRoutes } from "../guards/chain";
import { AppShell } from "./AppShell";
import { PALMYRA_REPOSITORY_URL, POWERED_BY_TEXT } from "./ShellFooter";
import { writeSiderCollapsed } from "./siderPreference";

const LOGOUT_URL = "*/api/v1/auth/logout";
const PREFERENCES_URL = "*/api/v1/profile/preferences";

function stubViewportWidth(width: number) {
  vi.stubGlobal("matchMedia", (query: string) => {
    const min = /min-width:\s*(\d+)px/.exec(query)?.[1];
    const max = /max-width:\s*(\d+)px/.exec(query)?.[1];
    const matches =
      min !== undefined ? width >= Number(min) : max !== undefined ? width <= Number(max) : false;
    return {
      matches,
      media: query,
      onchange: null,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      addListener: () => undefined,
      removeListener: () => undefined,
      dispatchEvent: () => false,
    };
  });
}

function shellRoutes(): RouteObject[] {
  return authenticatedRoutes([
    {
      element: <AppShell />,
      children: [{ path: "/overview", element: null }],
    },
  ]);
}

function bootState(role: "admin" | "user", bootstrap = bootstrapFixture()): BootState {
  return { bootstrap, me: meFixture({ role }) };
}

async function openAccountMenu() {
  await userEvent.click(await screen.findByRole("button", { name: "Account menu" }));
  const signOut = await screen.findByRole("menuitem", { name: "Sign out" });
  const menu = signOut.closest('[role="menu"]');
  if (!(menu instanceof HTMLElement)) {
    throw new Error("account menu not rendered");
  }
  return within(menu);
}

afterEach(() => {
  writeSiderCollapsed(false);
  resetSessionHarness();
  vi.unstubAllGlobals();
});

test("component_appshell_desktop_has_the_side_menu_with_a_home_logo", async () => {
  stubViewportWidth(1280);
  await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

  const sider = await screen.findByTestId("app-sider");
  const home = within(sider).getByTestId("app-home");
  expect(home.getAttribute("href")).toBe("/overview");
  expect(home.textContent).toContain("Palmyra");
  const nav = within(sider).getByRole("navigation", { name: "Primary navigation" });
  expect(within(nav).getByRole("link", { name: "Overview" }).getAttribute("href")).toBe(
    "/overview",
  );
  expect(within(nav).getByRole("link", { name: "My Files" }).getAttribute("href")).toBe("/files");
  expect(within(nav).queryByRole("link", { name: "Users" })).toBeNull();
  const header = screen.getByTestId("app-header");
  expect(within(header).getByRole("button", { name: "Language" })).toBeDefined();
  expect(within(header).getByRole("button", { name: "Theme" })).toBeDefined();
  expect(within(header).getByRole("button", { name: "Account menu" })).toBeDefined();
  expect(screen.getByTestId("app-main")).toBeDefined();
  expect(document.querySelector("[data-transfer-dock]")).not.toBeNull();
  expect(screen.queryByTestId("bottom-tabs")).toBeNull();
});

test("component_appshell_side_menu_adds_management_for_an_admin", async () => {
  stubViewportWidth(1280);
  const { router } = await renderRouter([...shellRoutes(), { path: "/admin/*", element: null }], {
    state: bootState("admin"),
    initialEntries: ["/overview"],
  });

  const nav = within(await screen.findByTestId("app-sider")).getByRole("navigation");
  expect(within(nav).getByText("Admin")).toBeDefined();
  expect(within(nav).getByRole("link", { name: "Settings" }).getAttribute("href")).toBe(
    "/admin/settings",
  );
  await userEvent.click(within(nav).getByRole("link", { name: "Users" }));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/admin/users");
  });
});

test("component_appshell_side_menu_collapses", async () => {
  stubViewportWidth(1280);
  await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

  const toggle = await screen.findByRole("button", { name: "Collapse navigation" });
  await userEvent.click(toggle);

  expect(
    screen.getByRole("button", { name: "Expand navigation" }).getAttribute("aria-expanded"),
  ).toBe("false");
});

test("component_appshell_tablet_opens_the_menu_in_a_drawer", async () => {
  stubViewportWidth(800);
  await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

  const header = await screen.findByTestId("app-header");
  expect(screen.queryByTestId("app-sider")).toBeNull();
  expect(within(header).getByTestId("app-home").getAttribute("href")).toBe("/overview");
  await userEvent.click(within(header).getByRole("button", { name: "Open navigation" }));

  const drawer = await screen.findByRole("dialog");
  expect(within(drawer).getByRole("link", { name: "My Files" })).toBeDefined();
  expect(screen.queryByTestId("bottom-tabs")).toBeNull();
});

test("component_appshell_phone_has_bottom_tabs", async () => {
  stubViewportWidth(375);
  await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

  const tabs = await screen.findByTestId("bottom-tabs");
  expect(within(tabs).getByRole("link", { name: "Overview" })).toBeDefined();
  expect(within(tabs).getByRole("link", { name: "My Files" })).toBeDefined();
});

test("component_user_menu_lists_personal_pages_for_a_user", async () => {
  stubViewportWidth(1280);
  const { router } = await renderRouter(
    [...shellRoutes(), { path: "/settings/*", element: null }],
    { state: bootState("user"), initialEntries: ["/overview"] },
  );

  const menu = await openAccountMenu();
  const labels = menu.getAllByRole("menuitem").map((item) => item.textContent);
  expect(labels).toEqual(["Profile", "Appearance", "Sign out"]);
  expect(screen.getByText("ada@example.test")).toBeDefined();

  await userEvent.click(menu.getByRole("menuitem", { name: "Profile" }));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/settings/profile");
  });
});

test("component_user_menu_shows_name_and_role_and_keeps_administration_in_the_side_menu", async () => {
  stubViewportWidth(1280);
  await renderRouter(shellRoutes(), { state: bootState("admin"), initialEntries: ["/overview"] });

  const button = await screen.findByRole("button", { name: "Account menu" });
  expect(button.textContent).toContain("Admin");
  const menu = await openAccountMenu();
  const labels = menu.getAllByRole("menuitem").map((item) => item.textContent);
  expect(labels).toEqual(["Profile", "Appearance", "Sign out"]);
});

test("component_role_comes_from_auth_me_never_bootstrap", async () => {
  stubViewportWidth(1280);
  const strayBootstrap = { ...bootstrapFixture() };
  Object.assign(strayBootstrap, { role: "admin", session: { user: { role: "admin" } } });

  await renderRouter(shellRoutes(), {
    state: { bootstrap: strayBootstrap, me: meFixture({ role: "user" }) },
    initialEntries: ["/overview"],
  });

  const nav = within(await screen.findByTestId("app-sider")).getByRole("navigation");
  expect(within(nav).queryByRole("link", { name: "Settings" })).toBeNull();
  expect(within(nav).queryByRole("link", { name: "Users" })).toBeNull();
});

test("component_header_theme_toggle_saves_the_preference", async () => {
  stubViewportWidth(1280);
  const bodies: unknown[] = [];
  server.use(
    http.patch(PREFERENCES_URL, async ({ request }) => {
      bodies.push(await request.json());
      return HttpResponse.json({ locale: "en-US", theme: "dark", accent: "default" });
    }),
  );
  await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

  await userEvent.click(await screen.findByRole("button", { name: "Theme" }));
  const dark = await screen.findByRole("menuitem", { name: /dark/i });
  const menu = dark.closest('[role="menu"]');
  if (!(menu instanceof HTMLElement)) {
    throw new Error("theme menu not rendered");
  }
  expect(within(menu).getAllByRole("menuitem")).toHaveLength(3);
  await userEvent.click(dark);

  await waitFor(() => {
    expect(bodies).toEqual([{ theme: "dark" }]);
  });
});

test("component_header_language_switcher_lists_instance_locales_and_saves", async () => {
  stubViewportWidth(1280);
  const bodies: unknown[] = [];
  server.use(
    http.patch(PREFERENCES_URL, async ({ request }) => {
      bodies.push(await request.json());
      return HttpResponse.json({ locale: "de-DE", theme: "system", accent: "default" });
    }),
  );
  const bootstrap = bootstrapFixture();
  await renderRouter(shellRoutes(), {
    state: bootState("user", bootstrap),
    initialEntries: ["/overview"],
  });

  await userEvent.click(await screen.findByRole("button", { name: "Language" }));
  await waitFor(() => {
    expect(document.querySelector('[role="menu"] [lang="de-DE"]')).not.toBeNull();
  });
  const menu = document.querySelector('[role="menu"] [lang="de-DE"]')?.closest('[role="menu"]');
  if (!(menu instanceof HTMLElement)) {
    throw new Error("language menu not rendered");
  }
  const items = within(menu).getAllByRole("menuitem");
  expect(items).toHaveLength(bootstrap.supportedLocales.length);
  const german = items.find((item) => item.querySelector('[lang="de-DE"]') !== null);
  if (german === undefined) {
    throw new Error("de-DE missing from the language menu");
  }
  await userEvent.click(german);

  await waitFor(() => {
    expect(bodies).toEqual([{ locale: "de-DE" }]);
  });
});

test("component_footer_version_and_powered_by_toggles", async () => {
  stubViewportWidth(1280);

  const shown = await renderRouter(shellRoutes(), {
    state: bootState("user"),
    initialEntries: ["/overview"],
  });
  await screen.findByTestId("app-shell");
  expect(screen.getByTestId("app-version").textContent).toBe("0.1.0");
  const poweredBy = screen.getByTestId("powered-by");
  expect(poweredBy.textContent).toBe(POWERED_BY_TEXT);
  expect(poweredBy.getAttribute("href")).toBe(PALMYRA_REPOSITORY_URL);
  shown.view.unmount();

  const withoutVersion = await renderRouter(shellRoutes(), {
    state: bootState("user", bootstrapFixture({ version: null })),
    initialEntries: ["/overview"],
  });
  await screen.findByTestId("app-shell");
  expect(screen.queryByTestId("app-version")).toBeNull();
  expect(screen.getByTestId("powered-by")).toBeDefined();
  withoutVersion.view.unmount();

  const withoutCredit = await renderRouter(shellRoutes(), {
    state: bootState("user", bootstrapFixture({ poweredByVisible: false })),
    initialEntries: ["/overview"],
  });
  await screen.findByTestId("app-shell");
  expect(screen.getByTestId("app-version").textContent).toBe("0.1.0");
  expect(screen.queryByTestId("powered-by")).toBeNull();
  withoutCredit.view.unmount();

  const withoutEither = await renderRouter(shellRoutes(), {
    state: bootState("user", bootstrapFixture({ version: null, poweredByVisible: false })),
    initialEntries: ["/overview"],
  });
  await screen.findByTestId("app-shell");
  expect(screen.queryByTestId("app-footer")).toBeNull();
  withoutEither.view.unmount();
});

test("component_powered_by_credit_text_and_link_are_fixed", async () => {
  stubViewportWidth(1280);
  const strayBootstrap = { ...bootstrapFixture() };
  Object.assign(strayBootstrap, {
    poweredBy: { text: "Sponsored by Someone", href: "https://evil.example/" },
    version: "9.9.9",
  });

  await renderRouter(shellRoutes(), {
    state: bootState("user", strayBootstrap),
    initialEntries: ["/overview"],
  });

  const poweredBy = await screen.findByTestId("powered-by");
  expect(poweredBy.textContent).toBe(POWERED_BY_TEXT);
  expect(poweredBy.getAttribute("href")).toBe(PALMYRA_REPOSITORY_URL);
  expect(screen.getByTestId("app-version").textContent).toBe("9.9.9");
});

test("component_user_menu_sign_out_delegates_to_the_accepted_logout", async () => {
  stubViewportWidth(1280);
  const calls = { logout: 0 };
  server.use(
    ...bootHandlers({ me: meFixture({ role: "admin" }) }).handlers,
    http.post(LOGOUT_URL, () => {
      calls.logout += 1;
      return new HttpResponse(null, { status: 204 });
    }),
  );
  const routes: RouteObject[] = [...shellRoutes(), { path: "/login", element: null }];
  const { router } = renderSession({ routes, initialEntries: ["/overview"] });
  const user = userEvent.setup();
  await screen.findByTestId("app-header");

  await user.click(screen.getByRole("button", { name: "Account menu" }));
  const signOut = await screen.findByRole("menuitem", { name: "Sign out" });
  await user.click(signOut);

  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/login");
  });
  expect(calls.logout).toBe(1);
});

test("component_sider_storage_shows_the_server_disk_to_an_admin", async () => {
  stubViewportWidth(1280);
  server.use(
    http.get("*/api/v1/admin/storage", () =>
      HttpResponse.json({
        provider: "local",
        totalBytes: 200 * 1024 ** 3,
        usedBytes: 50 * 1024 ** 3,
        availableBytes: 150 * 1024 ** 3,
      }),
    ),
  );
  await renderRouter(shellRoutes(), { state: bootState("admin"), initialEntries: ["/overview"] });

  const box = await screen.findByTestId("sider-storage");
  await waitFor(() => {
    expect(box.getAttribute("data-source")).toBe("disk");
  });
  expect(box.textContent).toContain("25%");
  expect(box.textContent).toContain("200");
  expect(within(box).getByRole("progressbar")).toBeDefined();
});

test("component_sider_storage_never_asks_a_user_for_the_server_disk", async () => {
  stubViewportWidth(1280);
  let asked = false;
  server.use(
    http.get("*/api/v1/admin/storage", () => {
      asked = true;
      return HttpResponse.json({}, { status: 403 });
    }),
    http.get("*/api/v1/profile/usage", () =>
      HttpResponse.json({
        usedBytes: 1024,
        quotaBytes: null,
        usedBytesExact: true,
        myFilesBytes: 1024,
        receivedBytes: 0,
        reservedBytes: 0,
        effectiveMaxFileSizeBytes: null,
      }),
    ),
  );
  await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

  const box = await screen.findByTestId("sider-storage");
  expect(box.getAttribute("data-source")).toBe("quota");
  expect(asked).toBe(false);
});
