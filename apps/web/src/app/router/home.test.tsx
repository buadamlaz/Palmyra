import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { bootHandlers, bootstrapFixture, meFixture } from "../../test/bootFixtures";
import { renderSession, resetSessionHarness, stubMatchMedia } from "../../test/renderSession";
import { server } from "../../test/server";
import { appRoutes } from "./routes";

beforeEach(() => {
  stubMatchMedia();
});

afterEach(() => {
  resetSessionHarness();
  delete document.documentElement.dataset.theme;
});

function openHome(
  bootstrap = bootstrapFixture({ homePageEnabled: true }),
  me = null as ReturnType<typeof meFixture> | null,
) {
  server.use(...bootHandlers({ bootstrap, me }).handlers);
  return renderSession({ routes: appRoutes, initialEntries: ["/"] });
}

describe("public home page", () => {
  test("a visitor gets the home page: one header, the pitch, the way in and the footer", async () => {
    const { router } = openHome();

    const home = await screen.findByTestId("home-page");
    expect(
      within(home).getByRole("heading", { level: 1, name: "File sharing, simple and secure" }),
    ).toBeDefined();
    expect(router.state.location.pathname).toBe("/");

    const header = screen.getByTestId("public-header");
    expect(within(header).getByRole("button", { name: "Language" })).toBeDefined();
    expect(within(header).getByRole("button", { name: "Theme" })).toBeDefined();
    expect(within(header).getByRole("button", { name: "Sign in" })).toBeDefined();

    // Palmr v3's privacy note, as plain text: no icon in front of it.
    const privacy = within(home).getByTestId("home-privacy");
    expect(privacy.textContent).toBe(
      "Built with privacy in mind. Your files are only accessible to those with the sharing link before upload. Forever free and open source.",
    );
    expect(privacy.querySelector("svg")).toBeNull();

    const footer = screen.getByTestId("app-footer");
    expect(within(footer).getByTestId("powered-by").textContent).toBe("Powered by Palmyra");
    expect(within(footer).getByTestId("app-version").textContent).toBe("0.1.0");
    // No documentation or other outside links on the page besides the credit.
    expect(
      screen.getAllByRole("link").filter((link) => link.getAttribute("href")?.startsWith("http")),
    ).toEqual([within(footer).getByTestId("powered-by")]);

    await userEvent.click(within(home).getByRole("button", { name: "Sign in" }));
    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/login");
    });
  });

  test("the version stays hidden while the administrator hides it", async () => {
    openHome(bootstrapFixture({ homePageEnabled: true, version: null }));
    await screen.findByTestId("home-page");
    expect(screen.queryByTestId("app-version")).toBeNull();
  });

  test("with the home page off, the address opens the sign-in page", async () => {
    const { router } = openHome(bootstrapFixture({ homePageEnabled: false }));
    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/login");
    });
    expect(screen.queryByTestId("home-page")).toBeNull();
  });

  test("a signed-in user goes to the dashboard", async () => {
    const { router } = openHome(bootstrapFixture({ homePageEnabled: true }), meFixture());
    await waitFor(() => {
      expect(router.state.location.pathname).toBe("/overview");
    });
  });

  test("a visitor picks a language: the page switches and the browser remembers it", async () => {
    openHome();
    await screen.findByTestId("home-page");

    await userEvent.click(screen.getByRole("button", { name: "Language" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Türkçe/ }));

    expect(
      await screen.findByRole("heading", { level: 1, name: "Dosya paylaşımı, basit ve güvenli" }),
    ).toBeDefined();
    expect(window.localStorage.getItem("palmyra.visitor.locale")).toBe("tr-TR");
  });

  test("a visitor picks a theme (system by default) and the browser remembers it", async () => {
    openHome();
    await screen.findByTestId("home-page");
    expect(document.documentElement.dataset.theme).toBe("light");

    await userEvent.click(screen.getByRole("button", { name: "Theme" }));
    const menu = await screen.findByRole("menu");
    expect(
      within(menu)
        .getByRole("menuitem", { name: /System/ })
        .classList.contains("ant-dropdown-menu-item-selected"),
    ).toBe(true);
    await userEvent.click(within(menu).getByRole("menuitem", { name: /Dark/ }));

    await waitFor(() => {
      expect(document.documentElement.dataset.theme).toBe("dark");
    });
    expect(window.localStorage.getItem("palmyra.visitor.theme")).toBe("dark");
  });
});
