import { act, screen, waitFor, within } from "@testing-library/react";
import { http } from "msw";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { GRACE_ID } from "../../test/adminServer";
import { errorEnvelope, meFixture } from "../../test/bootFixtures";
import { installProviderServer } from "../../test/providerServer";
import { renderAdmin } from "../../test/renderAdmin";
import { server } from "../../test/server";
import { resetSessionHarness, stubMatchMedia } from "../../test/renderSession";
import { qk } from "../../shared/api/query-keys";

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  resetSessionHarness();
  vi.restoreAllMocks();
});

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

const ADMIN_PATHS = [
  "/admin",
  "/admin/users",
  `/admin/users/${GRACE_ID}`,
  "/admin/audit",
  "/admin/security",
  "/admin/smtp",
  "/admin/providers",
];

describe("RequireAdmin on every Admin route", () => {
  test.each(ADMIN_PATHS)(
    "a non-admin is shown the 403 panel at %s and nothing is fetched",
    async (path) => {
      const { state, router } = renderAdmin(path, { me: meFixture({ role: "user" }) });

      expect(await screen.findByRole("heading", { level: 1, name: "Access denied" })).toBeDefined();
      expect(router.state.location.pathname).toBe(path);
      expect(screen.queryByTestId("admin-page")).toBeNull();
      expect(screen.queryByTestId("app-shell")).toBeNull();
      expect(state.calls.users).toBe(0);
      expect(state.calls.user).toBe(0);
      expect(state.calls.invites).toBe(0);
      expect(state.calls.settings).toEqual({});
    },
  );

  test("an anonymous visitor is sent to sign-in with the Admin path preserved", async () => {
    const { router } = renderAdmin("/admin/security", { me: meFixture() });
    await screen.findByRole("heading", { level: 1, name: "Access denied" });
    expect(router.state.location.pathname).toBe("/admin/security");
  });

  test("an administrator with a forced password change never reaches Admin", async () => {
    const { router } = renderAdmin("/admin/users", {
      me: meFixture({ role: "admin", restriction: "must_change_password" }),
    });

    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/login/forced-password-change");
    });
    expect(screen.queryByTestId("admin-page")).toBeNull();
  });

  test("an administrator that must enroll two-factor never reaches Admin", async () => {
    // The enrollment page starts an enrollment as soon as it mounts; answer
    // it here so the request cannot land in the next test.
    let enrollStarted = false;
    server.use(
      http.post("*/api/v1/auth/2fa/enroll", () => {
        enrollStarted = true;
        return errorEnvelope("INTERNAL_ERROR", 500, "req-enroll");
      }),
    );
    const { router } = renderAdmin("/admin/smtp", {
      me: meFixture({ role: "admin", restriction: "mfa_enrollment_required" }),
    });

    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/login/enroll-2fa");
    });
    expect(screen.queryByTestId("admin-page")).toBeNull();
    await waitFor(() => {
      expect(enrollStarted).toBe(true);
    });
  });
});

describe("AdminLayout", () => {
  test("/admin redirects to the v3 users page inside the shell, with a breadcrumb home", async () => {
    const { router } = renderAdmin("/admin");

    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/admin/users");
    });
    expect(await screen.findByTestId("admin-page")).toBeDefined();
    expect(screen.getByTestId("app-shell")).toBeDefined();
    expect(await screen.findByRole("heading", { level: 1, name: "Users" })).toBeDefined();
    const header = screen.getByTestId("page-header");
    expect(within(header).getByRole("link", { name: "Overview" }).getAttribute("href")).toBe(
      "/overview",
    );
    expect(screen.queryByRole("navigation", { name: "Administration sections" })).toBeNull();
    expect(screen.getAllByRole("heading", { level: 1 })).toHaveLength(1);
  });

  test("the settings page shows the v3 groups closed until one is opened", async () => {
    const { user } = renderAdmin("/admin/settings");

    expect(await screen.findByRole("heading", { level: 1, name: "Settings" })).toBeDefined();
    const toggles = await screen.findAllByRole("button", { expanded: false });
    expect(
      ["general", "email", "providers", "security", "storage", "backup"].map((key) =>
        within(screen.getByTestId(`settings-group-${key}`))
          .getByRole("button")
          .getAttribute("aria-expanded"),
      ),
    ).toEqual(["false", "false", "false", "false", "false", "false"]);
    expect(toggles.length).toBeGreaterThanOrEqual(6);
    expect(screen.queryByTestId("settings-quotas")).toBeNull();

    await user.click(within(screen.getByTestId("settings-group-storage")).getByRole("button"));
    expect(await screen.findByTestId("settings-quotas")).toBeDefined();
  });

  test.each([
    ["/admin/smtp", "#email", ["email"]],
    ["/admin/providers", "#providers", ["providers"]],
    ["/admin/security", "#general,security,storage", ["general", "security", "storage"]],
  ])("%s opens the settings page with its groups expanded", async (path, hash, groups) => {
    const { router, state } = renderAdmin(path);
    // The expanded providers group loads the provider list and password sign-in.
    installProviderServer(state);

    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/admin/settings");
    });
    expect(router.state.location.hash).toBe(hash);
    await screen.findByTestId("admin-settings-page");
    for (const key of ["general", "email", "providers", "security", "storage", "backup"]) {
      expect(
        within(screen.getByTestId(`settings-group-${key}`))
          .getAllByRole("button")[0]
          ?.getAttribute("aria-expanded"),
      ).toBe(String(groups.includes(key)));
    }
  });

  test("the side menu offers Settings and Users to administrators", async () => {
    stubViewportWidth(1280);
    renderAdmin("/admin/users");
    await screen.findByTestId("admin-page");

    const nav = within(await screen.findByTestId("app-sider")).getByRole("navigation");
    expect(within(nav).getByRole("link", { name: "Settings" }).getAttribute("href")).toBe(
      "/admin/settings",
    );
    const users = within(nav).getByRole("link", { name: "Users" });
    expect(users.closest("li")?.className).toContain("ant-menu-item-selected");
  });

  test.each(["/admin/storage", "/admin/branding", "/admin/invites"])(
    "%s is not registered yet",
    async (path) => {
      renderAdmin(path);

      expect(
        await screen.findByRole("heading", { level: 1, name: "Page not found" }),
      ).toBeDefined();
    },
  );
});

describe("route loaders", () => {
  async function startAtOverview(options: Parameters<typeof renderAdmin>[1] = {}) {
    const harness = renderAdmin("/overview", options);
    await screen.findByTestId("overview-page");
    return harness;
  }

  test("/admin/security opens the security group, which loads its settings once", async () => {
    const { router, state } = await startAtOverview();

    await act(async () => {
      await router.navigate("/admin/security");
    });

    expect(await screen.findByTestId("settings-security")).toBeDefined();
    await waitFor(() => {
      expect(state.calls.settings.security).toBe(1);
    });
  });

  test("the General group asks once: the full read fills the general and network forms", async () => {
    const { router, state } = await startAtOverview();

    await act(async () => {
      await router.navigate("/admin/settings#general");
    });

    expect(await screen.findByTestId("settings-general")).toBeDefined();
    expect(await screen.findByTestId("settings-network")).toBeDefined();
    await waitFor(() => {
      expect(state.calls.settings.all).toBe(1);
    });
    expect(state.calls.settings.general).toBeUndefined();
    expect(state.calls.settings.network).toBeUndefined();
    // SMTP is not kept from that read.
    expect(state.calls.settings.smtp).toBeUndefined();
  });

  test("/admin/smtp primes the smtp settings query", async () => {
    const { router, queryClient, state } = await startAtOverview();

    await act(async () => {
      await router.navigate("/admin/smtp");
    });

    expect(queryClient.getQueryState(qk.admin.settings("smtp"))).toBeDefined();
    await screen.findByTestId("smtp-settings");
    await waitFor(() => {
      expect(state.calls.settings.smtp).toBe(1);
    });
  });

  test("/admin/users primes the users query for the URL params", async () => {
    const { router, queryClient, state } = await startAtOverview();

    await act(async () => {
      await router.navigate("/admin/users?view=users&role=admin&sort=username%3Aasc");
    });

    const key = qk.admin.users({
      q: "",
      role: "admin",
      status: null,
      sort: "username:asc",
      cursor: null,
      limit: 25,
    });
    expect(queryClient.getQueryState(key)).toBeDefined();
    await screen.findByRole("link", { name: "Ada Lovelace" });
    expect(state.userListQueries).toHaveLength(1);
    expect(state.userListQueries[0]).toContain("role=admin");
    expect(state.userListQueries[0]).toContain("sort=username%3Aasc");
  });

  test("the invites view primes the invites query instead", async () => {
    const { router, queryClient, state } = await startAtOverview();

    await act(async () => {
      await router.navigate("/admin/users?view=invites&status=pending");
    });

    expect(
      queryClient.getQueryState(qk.admin.invites({ status: "pending", cursor: null, limit: 25 })),
    ).toBeDefined();
    await screen.findByText("invitee@example.test");
    expect(state.calls.invites).toBe(1);
    expect(state.calls.users).toBe(0);
  });

  test("a non-admin navigation never primes an Admin query", async () => {
    const { router, queryClient, state } = await startAtOverview({
      me: meFixture({ role: "user" }),
    });

    await act(async () => {
      await router.navigate("/admin/security");
    });

    expect(await screen.findByRole("heading", { level: 1, name: "Access denied" })).toBeDefined();
    expect(queryClient.getQueryState(qk.admin.settings("security"))).toBeUndefined();
    expect(state.calls.settings).toEqual({});
  });
});
