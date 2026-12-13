import { screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { bootstrapFixture } from "../../test/bootFixtures";
import { renderRouter } from "../../test/renderRouter";
import {
  AUTH_BACKGROUND_POSITION,
  AUTH_BACKGROUND_SIZE,
  AUTH_GLOW_FALLBACK,
  AUTH_GLOW_OPACITY,
  AuthLayout,
  withAlpha,
} from "./AuthLayout";

const PAGE_TITLE = "Sign in";

afterEach(() => {
  document.head.querySelectorAll("base").forEach((element) => {
    element.remove();
  });
});

async function renderLayout(bootstrap = bootstrapFixture(), backgroundUrl: string | null = null) {
  await renderRouter(
    [
      {
        element: <AuthLayout backgroundUrl={backgroundUrl} />,
        children: [{ path: "/login", element: <h1>{PAGE_TITLE}</h1> }],
      },
    ],
    { state: { bootstrap, me: null }, initialEntries: ["/login"] },
  );
  await screen.findByRole("heading", { level: 1 });
}

test("component_auth_layout_renders_instance_branding", async () => {
  const base = document.createElement("base");
  base.href = "/palmyra/";
  document.head.append(base);

  await renderLayout(
    bootstrapFixture({ appName: "Acme Files", logoUrl: "/api/v1/public/branding/logo" }),
  );

  expect(screen.getByRole("main")).toBeDefined();
  const brand = screen.getByTestId("auth-brand");
  expect(brand.textContent).toBe("Acme Files");
  expect(brand.querySelector("img")?.getAttribute("src")).toBe(
    "/palmyra/api/v1/public/branding/logo",
  );
  expect(brand.querySelector("img")?.getAttribute("alt")).toBe("");
});

test("a disabled logo renders the name only", async () => {
  await renderLayout(bootstrapFixture({ logoUrl: null }));

  expect(screen.getByTestId("auth-brand").querySelector("img")).toBeNull();
});

test("without a configured background the slot stays empty", async () => {
  await renderLayout(bootstrapFixture(), null);
  const plain = document.querySelector<HTMLElement>("[data-auth-background]");
  expect(plain?.dataset.authBackground).toBe("none");
  expect(plain?.style.backgroundImage ?? "").not.toContain("url(");
});

test("component_auth_layout_background_slot_uses_cover_center_center", async () => {
  await renderLayout(bootstrapFixture(), "/api/v1/public/branding/login-background");
  const layout = document.querySelector<HTMLElement>("[data-auth-background]");

  expect(AUTH_BACKGROUND_SIZE).toBe("cover");
  expect(AUTH_BACKGROUND_POSITION).toBe("center center");
  expect(layout?.dataset.authBackground).toBe("image");
  expect(layout?.style.backgroundImage).toContain("/api/v1/public/branding/login-background");
  expect(layout?.style.backgroundSize).toBe("cover");
  expect(layout?.style.backgroundPosition).toBe("center center");
});

test("the backdrop draws two decorative glows behind a frosted card", async () => {
  await renderLayout();

  const glows = [...document.querySelectorAll<HTMLElement>("[data-auth-glow]")];
  expect(glows.map((glow) => glow.dataset.authGlow)).toEqual(["start", "end"]);
  for (const glow of glows) {
    expect(glow.getAttribute("aria-hidden")).toBe("true");
    expect(glow.style.pointerEvents).toBe("none");
    expect(glow.style.position).toBe("absolute");
    expect(glow.style.width).toBe("140%");
    expect(glow.style.height).toBe("140%");
    expect(glow.style.opacity).toBe(String(AUTH_GLOW_OPACITY.light));
  }
  expect(glows[0]?.style.top).toBe("-20%");
  expect(glows[0]?.style.left).toBe("-20%");
  expect(glows[1]?.style.bottom).toBe("-20%");
  expect(glows[1]?.style.right).toBe("-20%");
  const layout = document.querySelector<HTMLElement>("[data-auth-background]");
  expect(layout?.style.overflow).toBe("hidden");
});

test("the glow colour follows the theme primary and falls back to the v3 green", () => {
  expect(withAlpha("#22812a", 0.08, AUTH_GLOW_FALLBACK)).toBe("rgba(34, 129, 42, 0.08)");
  expect(withAlpha("#fff", 0.6, "white")).toBe("rgba(255, 255, 255, 0.6)");
  expect(withAlpha("hsl(120, 50%, 50%)", 0.08, AUTH_GLOW_FALLBACK)).toBe(AUTH_GLOW_FALLBACK);
});
