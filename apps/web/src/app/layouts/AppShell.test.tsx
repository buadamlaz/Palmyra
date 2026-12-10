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
  resetSessionHarness();
  vi.unstubAllGlobals();
});

test.each([1280, 768, 375])(
  "component_appshell_is_a_v3_top_bar_without_side_navigation_at_%ipx",
  async (width) => {
    stubViewportWidth(width);
    await renderRouter(shellRoutes(), { state: bootState("user"), initialEntries: ["/overview"] });

    const header = await screen.findByTestId("app-header");
    const home = within(header).getByTestId("app-home");
    expect(home.getAttribute("href")).toBe("/overview");
    expect(home.textContent).toContain("Palmyra");
    expect(within(header).getByRole("button", { name: "Language" })).toBeDefined();
    expect(within(header).getByRole("button", { name: "Theme" })).toBeDefined();
    expect(within(header).getByRole("button", { name: "Account menu" })).toBeDefined();
    expect(screen.getByTestId("app-main")).toBeDefined();
    expect(document.querySelector("[data-transfer-dock]")).not.toBeNull();
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByTestId("app-sider")).toBeNull();
    expect(screen.queryByTestId("bottom-tabs")).toBeNull();
  },
);

test("component_user_menu_lists_personal_pages_for_a_user", async () => {
  stubViewportWidth(1280);
  const { router } = await renderRouter(
    [...shellRoutes(), { path: "/settings/*", element: null }],
    { state: bootState("user"), initialEntries: ["/overview"] },
  );

  const menu = await openAccountMenu();
  const labels = menu.getAllByRole("menuitem").map((item) => item.textContent);
  expect(labels).toEqual(["Profile", "Appearance", "Security", "Sign out"]);
  expect(screen.getByText("ada@example.test")).toBeDefined();

  await userEvent.click(menu.getByRole("menuitem", { name: "Profile" }));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/settings/profile");
  });
});

test("component_user_menu_adds_administration_for_an_admin", async () => {
  stubViewportWidth(1280);
  const { router } = await renderRouter([...shellRoutes(), { path: "/admin/*", element: null }], {
    state: bootState("admin"),
    initialEntries: ["/overview"],
  });

  const menu = await openAccountMenu();
  const labels = menu.getAllByRole("menuitem").map((item) => item.textContent);
  expect(labels).toEqual([
    "Profile",
    "Appearance",
    "Security",
    "Administration",
    "Users",
    "Sign out",
  ]);

  await userEvent.click(menu.getByRole("menuitem", { name: "Users" }));
  await waitFor(() => {
    expect(router.state.location.pathname).toBe("/admin/users");
  });
});

test("component_role_comes_from_auth_me_never_bootstrap", async () => {
  stubViewportWidth(1280);
  const strayBootstrap = { ...bootstrapFixture() };
  Object.assign(strayBootstrap, { role: "admin", session: { user: { role: "admin" } } });

  await renderRouter(shellRoutes(), {
    state: { bootstrap: strayBootstrap, me: meFixture({ role: "user" }) },
    initialEntries: ["/overview"],
  });

  const menu = await openAccountMenu();
  expect(menu.queryByRole("menuitem", { name: "Administration" })).toBeNull();
  expect(menu.queryByRole("menuitem", { name: "Users" })).toBeNull();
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
  const options = (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
  expect(options).toHaveLength(3);
  await userEvent.click(screen.getByRole("menuitem", { name: /dark/i }));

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
  const items = await screen.findAllByRole("menuitem");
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
